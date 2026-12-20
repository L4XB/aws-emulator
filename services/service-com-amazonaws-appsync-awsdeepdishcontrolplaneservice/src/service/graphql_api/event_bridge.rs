// SPDX-License-Identifier: CC0-1.0

//! What a resolver step whose data source is of the `AMAZON_EVENTBRIDGE` type DOES: it
//! PUBLISHES the events its request half returned onto the bus the data source was configured
//! with ([`EventBridgeDataSourceConfig$eventBusArn`], "Amazon EventBridge settings"), under the
//! permissions of the role the data source names (`DataSource$serviceRoleArn`: "The system
//! assumes this role when accessing the data source").
//!
//! The request half of such a step returns the data source's own request object: an
//! `operation` naming the call to make — `PutEvents` is the one an EventBridge data source
//! serves — and `events`, the list of events to publish, each carrying `source`, `detailType`
//! and a `detail` OBJECT, with `resources` and `time` where the event states them. The result
//! the response half is then handed is the EventBridge answer, `Entries` (one entry per event,
//! in the order they were published, carrying the `EventId` of the event or the `ErrorCode`
//! and `ErrorMessage` of the entry that failed) and `FailedEntryCount`.
//!
//! Two things make this a real publication rather than a reported one:
//!
//! * the events reach EventBridge ITSELF — the in-process hop into this same emulator
//!   (`service_common::eventbridge_client`), so the bus's own rules decide which of them
//!   reach which target, and the `EventId` a step reports is the id that service minted;
//! * the role the data source names has to ALLOW the publication. AppSync acts under that
//!   role rather than under the caller's own credentials, so a role whose policies withhold
//!   `events:PutEvents` on the configured bus publishes nothing, and the step is reported as
//!   one that did not resolve with the sentence AWS refuses an unauthorized call with
//!   (`service_common::iam_authorization`).
//!
//! The three members an event is published by — `source`, `detailType` and `detail` — are
//! EventBridge's OWN to judge, and it judges them one entry at a time: "If you include event
//! entries in a request that do not include each of those properties, EventBridge fails that
//! entry". So they are carried to the hop exactly as the request states them, absent, blank or
//! of another form included, and the answer this step is handed is that service's verbatim —
//! one row per request entry in the request's order, each carrying either the `EventId` of the
//! event that was published or the `ErrorCode` and `ErrorMessage` of the entry that failed,
//! with `FailedEntryCount` counting the failed rows. A batch whose middle entry EventBridge
//! fails still publishes the rest, and the step reports no error for it: the per-entry channel
//! IS the report.
//!
//! What is refused before the hop is only a request no publication can be built from at all: a
//! data source configured with no bus, an `operation` this data source does not serve, a
//! request stating no `events` list, more events than one publication carries, an event that is
//! not a JSON object, and `resources` or `time` of a form no entry can carry them in.
//!
//! An event's `time` is read as the RFC 3339 timestamp it is — EVERY form RFC 3339 admits, `Z`
//! and a numeric UTC offset alike (`2031-01-02T03:04:05+02:00`, which is what a date library
//! writes by default, so a real client sends it) — and the INSTANT it names is what is
//! published, so the envelope EventBridge delivers carries that same instant in UTC. Only text
//! that is no RFC 3339 timestamp in any of those forms is refused, and the reading is the
//! tree's one reading of a `date-time` string (`service_common::date_time_json::date_time_of`)
//! rather than a second one of this crate's own.

use ::serde_json::{json, Map as JsonMap, Value as Json};

use super::PlaneContext;

/// The `AMAZON_EVENTBRIDGE` data source a step resolves against, as the step's own record
/// carries it: the name the step names it by, the bus its events go to and the role the
/// publication is authorized against.
#[derive(Debug, Clone, Copy)]
pub struct Configured<'a> {
    /// The data source's name, which an error of the step names it by.
    pub name: &'a str,
    /// `eventBridgeConfig.eventBusArn` — "The ARN of the event bus" the events go to.
    pub event_bus_arn: Option<&'a str>,
    /// `serviceRoleArn`, the role AppSync publishes under, or `None` for a data source that
    /// names none.
    pub service_role_arn: Option<&'a str>,
}

/// Publish the events `requested` carries onto `source`'s bus and answer the result the step's
/// response half is handed, or what the step did not resolve with — a [`Refused`], whose type
/// is what the step's own `ctx.error.type` carries.
pub async fn published(
    context: &PlaneContext,
    source: &Configured<'_>,
    requested: &Json,
) -> Result<Json, Refused> {
    let Some(bus) = source
        .event_bus_arn
        .map(str::trim)
        .filter(|arn| !arn.is_empty())
    else {
        return Err(Refused::request(format!(
            "{NO_EVENT_BUS} {}.",
            source.name
        )));
    };
    let operation = requested
        .get(OPERATION_MEMBER)
        .and_then(Json::as_str)
        .unwrap_or_default();
    if operation != PUT_EVENTS_OPERATION {
        return Err(Refused::request(format!(
            "{ONE_OPERATION} {PUT_EVENTS_OPERATION}, and this request names {operation:?}."
        )));
    }
    let entries = read_entries(requested).map_err(Refused::request)?;
    // The publication is made UNDER the data source's role, so whether that role may make it
    // is decided before anything is published: a role that withholds it publishes nothing.
    if let Some(role_arn) = source.service_role_arn {
        // Taking the role ON comes first: a role whose trust policy withholds the assume from
        // this service publishes nothing, and that refusal is AppSync's OWN rather than anything
        // the bus's service answered ([`super::data_source_role::unassumable`]).
        if let Some(refusal) = super::data_source_role::unassumable(context, role_arn).await {
            return Err(Refused {
                message: refusal,
                error_type: super::data_source_role::UNAUTHORIZED_ERROR_TYPE.to_string(),
            });
        }
        if let Some(refusal) = withheld(context, role_arn, bus).await {
            return Err(Refused {
                message: refusal,
                error_type: answered_error_type(ACCESS_DENIED_EXCEPTION),
            });
        }
    }
    let answer = ::service_common::eventbridge_client::eventbridge_client(
        &context.callback,
        &context.region,
    )
    .put_events()
    .set_entries(Some(
        entries
            .iter()
            .map(|entry| entry.published(bus))
            .collect::<Vec<_>>(),
    ))
    .send()
    .await;
    let answer = match answer {
        Ok(answer) => answer,
        Err(error) => {
            // What the owning service ANSWERED about the publication, which is what a client
            // of this field has to act on: the error class and the sentence EventBridge
            // published, as every caller of another service in this tree reports one.
            use ::aws_sdk_eventbridge::error::ProvideErrorMetadata;
            let code = error.code().unwrap_or(UNKNOWN_ERROR_CODE);
            return Err(Refused {
                message: error.message().unwrap_or(NOT_PUBLISHED).to_string(),
                error_type: answered_error_type(code),
            });
        }
    };
    let published: Vec<Json> = answer
        .entries()
        .iter()
        .map(|entry| {
            let mut reported = JsonMap::new();
            if let Some(event_id) = entry.event_id() {
                reported.insert(EVENT_ID_MEMBER.to_string(), json!(event_id));
            }
            if let Some(code) = entry.error_code() {
                reported.insert(ERROR_CODE_MEMBER.to_string(), json!(code));
            }
            if let Some(message) = entry.error_message() {
                reported.insert(ERROR_MESSAGE_MEMBER.to_string(), json!(message));
            }
            Json::Object(reported)
        })
        .collect();
    Ok(json!({
        ENTRIES_MEMBER: published,
        FAILED_ENTRY_COUNT_MEMBER: answer.failed_entry_count(),
    }))
}

/// Why a step resolving against an `AMAZON_EVENTBRIDGE` data source did not resolve: the
/// sentence it states, and the `errorType` it is of.
///
/// AppSync reports both to the step's own `ctx.error` (`message` and `type`), which is what a
/// definition reads to decide the field — and what it re-raises with where it calls
/// `util.error(ctx.error.message, ctx.error.type)`.
#[derive(Debug, Clone)]
pub struct Refused {
    pub message: String,
    pub error_type: String,
}

impl Refused {
    /// A request this data source cannot act on: the step's own definition produced it, so it
    /// is an error of that CODE rather than anything the owning service answered.
    fn request(message: String) -> Self {
        Self {
            message,
            error_type: REQUEST_ERROR_TYPE.to_string(),
        }
    }
}

/// The `errorType` of what the OWNING service answered about the publication: AppSync reports
/// a downstream refusal as the service it came from and that service's own error class.
fn answered_error_type(code: &str) -> String {
    format!("{ANSWERED_ERROR_TYPE_PREFIX}{code}")
}

/// One event of the request, read as the entry it is published as.
///
/// The three members EventBridge judges per entry are held as the request states them — `None`
/// where the event states none — because that service decides each of them on the entry's own
/// row rather than refusing the publication.
#[derive(Debug, Clone)]
struct Entry {
    source: Option<String>,
    detail_type: Option<String>,
    /// The event's `detail`, as the JSON TEXT of whatever the event carries: an object is the
    /// detail of an event, and anything else is text the owning service fails that entry for.
    detail: Option<String>,
    resources: Vec<String>,
    time: Option<::aws_smithy_types::DateTime>,
}

impl Entry {
    /// This entry as the one `PutEvents` publishes onto `bus`.
    fn published(&self, bus: &str) -> ::aws_sdk_eventbridge::types::PutEventsRequestEntry {
        let mut entry = ::aws_sdk_eventbridge::types::PutEventsRequestEntry::builder()
            .set_source(self.source.clone())
            .set_detail_type(self.detail_type.clone())
            .set_detail(self.detail.clone())
            .event_bus_name(bus.to_string())
            .set_resources(Some(self.resources.clone()));
        if let Some(time) = self.time {
            entry = entry.time(time);
        }
        entry.build()
    }
}

/// The events `requested` publishes, in the order it states them, or the sentence the whole
/// request is refused with.
///
/// Only a request no publication can be built from is refused here; what one ENTRY states about
/// itself is EventBridge's to judge, on that entry's own row of the answer.
fn read_entries(requested: &Json) -> Result<Vec<Entry>, String> {
    let Some(events) = requested.get(EVENTS_MEMBER) else {
        return Err(format!("{NO_EVENTS} {EVENTS_MEMBER}."));
    };
    let Some(events) = events.as_array() else {
        return Err(format!("{EVENTS_ARE_A_LIST} {EVENTS_MEMBER}."));
    };
    if events.is_empty() || events.len() > MAX_ENTRIES {
        return Err(format!(
            "{EVENTS_PER_REQUEST} {MAX_ENTRIES}, and this request carries {}.",
            events.len()
        ));
    }
    events
        .iter()
        .enumerate()
        .map(|(index, event)| read_entry(index, event))
        .collect()
}

/// One event of the request as the entry it is published as, or the sentence the request is
/// refused with — which LOCATES the offending value in the request the step's own definition
/// produced ([`member_path`]), because a request carries several events and the value that
/// cannot be published is the one a client has to correct.
///
/// Only what this data source cannot build an entry from is refused; `source`, `detailType` and
/// `detail` are carried as the event states them, for EventBridge to judge per entry.
fn read_entry(index: usize, event: &Json) -> Result<Entry, String> {
    let Some(members) = event.as_object() else {
        return Err(format!(
            "{AN_EVENT_IS_AN_OBJECT} {}.",
            event_path(index)
        ));
    };
    // Carried as stated: an event that states one of these as nothing, as blank text or as
    // another JSON form is an event EventBridge fails on its own row of the answer, while the
    // other events of the same request are published.
    let text = |member: &str| -> Option<String> {
        members
            .get(member)
            .and_then(Json::as_str)
            .map(str::to_string)
    };
    let source = text(SOURCE_MEMBER);
    let detail_type = text(DETAIL_TYPE_MEMBER);
    // `Detail` travels as JSON TEXT, so whatever the event carries is rendered as the text of
    // what it is — "a valid JSON object. There is no other schema imposed" for an object, and
    // for anything else the text the owning service fails that entry's own row for. An event
    // stating no detail at all carries none.
    let detail = match members.get(DETAIL_MEMBER) {
        None | Some(Json::Null) => None,
        Some(detail) => Some(detail.to_string()),
    };
    let resources = match members.get(RESOURCES_MEMBER) {
        None | Some(Json::Null) => Vec::new(),
        Some(Json::Array(named)) => named
            .iter()
            .map(|resource| {
                resource.as_str().map(str::to_string).ok_or_else(|| {
                    format!(
                        "{A_RESOURCE_IS_AN_ARN} {}.",
                        member_path(index, RESOURCES_MEMBER)
                    )
                })
            })
            .collect::<Result<Vec<String>, String>>()?,
        Some(_) => {
            return Err(format!(
                "{RESOURCES_ARE_A_LIST} {}.",
                member_path(index, RESOURCES_MEMBER)
            ))
        }
    };
    // Every form RFC 3339 admits names an instant, so every one of them is read: the shared
    // reading takes the `Z` form and the numeric UTC offset alike and answers the instant,
    // which is what gets published. Text that names no instant at all is what is refused.
    let time = match members.get(TIME_MEMBER) {
        None | Some(Json::Null) => None,
        Some(Json::String(at)) => Some(
            ::service_common::date_time_json::date_time_of(at).ok_or_else(|| no_time_format(index))?,
        ),
        Some(_) => return Err(no_time_format(index)),
    };
    Ok(Entry {
        source,
        detail_type,
        detail,
        resources,
        time,
    })
}

/// The sentence a `time` naming no instant at all is refused with: AWS's own wording for a
/// timestamp it could not read, closing on the request path of the value a client has to
/// correct ([`member_path`]).
fn no_time_format(index: usize) -> String {
    format!(
        "{NOT_IN_TIME_FORMAT_FOR}{}{USE_RFC3339_FORMAT}",
        member_path(index, TIME_MEMBER)
    )
}

/// Where one event of the request sits, as a refusal locates it: the member path of that
/// event within the request the step's definition produced, from that request's own root
/// (`$`).
fn event_path(index: usize) -> String {
    format!("$[{EVENTS_MEMBER}][{index}]")
}

/// Where one MEMBER of one event sits, the same way.
fn member_path(index: usize, member: &str) -> String {
    format!("{}[{member}]", event_path(index))
}

/// The sentence AWS refuses the publication with when the permissions in force on the data
/// source's role do not allow it on the configured bus, or `None` when nothing is known
/// against it.
///
/// The question — and its answer's wording — belongs to every data-source type that CALLS
/// something under the role the data source names, so it is asked in the one place that reads
/// it ([`super::data_source_role`]); what this data source contributes is the action its own
/// call performs and the resource it acts on.
async fn withheld(context: &PlaneContext, role_arn: &str, bus_arn: &str) -> Option<String> {
    super::data_source_role::withheld(context, role_arn, PUT_EVENTS_ACTION, bus_arn).await
}

/// The IAM action a publication onto an event bus is authorized by ("Actions defined by Amazon
/// EventBridge", `PutEvents`).
const PUT_EVENTS_ACTION: &str = "events:PutEvents";

/// The error class a call no identity-based policy allows is refused with, which every AWS
/// service words an authorization refusal as; the SENTENCE is the tree's one wording of that
/// refusal (`::service_common::iam_authorization`).
const ACCESS_DENIED_EXCEPTION: &str = "AccessDeniedException";

/// The `errorType` a step's failure is reported under.
///
/// AppSync publishes no document stating these two strings, so they are this emulator's, chosen
/// for the ONE thing a client branches on: WHOSE failure it is. A request the data source
/// cannot act on is a failure of the resolver's own definition — the `code` or the template
/// that produced it — so it is reported as one of that code
/// ([`super::data_source_role::REQUEST_FAULT_ERROR_TYPE`], the one spelling every calling data
/// source of this endpoint states it in); a refusal the OWNING service
/// answered is reported as that service and that service's own error class, the
/// `<service>:<error class>` form a downstream refusal is read by (`AccessDeniedException` for
/// a publication no identity-based policy allows, which is how every AWS service words an
/// authorization refusal).
const REQUEST_ERROR_TYPE: &str = super::data_source_role::REQUEST_FAULT_ERROR_TYPE;
const ANSWERED_ERROR_TYPE_PREFIX: &str = "EventBridge:";

/// The one call an `AMAZON_EVENTBRIDGE` data source serves, as the request's own `operation`
/// member names it.
const PUT_EVENTS_OPERATION: &str = "PutEvents";

/// The members of the request this data source is handed, and of the result it answers with.
const OPERATION_MEMBER: &str = "operation";
const EVENTS_MEMBER: &str = "events";
const SOURCE_MEMBER: &str = "source";
const DETAIL_TYPE_MEMBER: &str = "detailType";
const DETAIL_MEMBER: &str = "detail";
const RESOURCES_MEMBER: &str = "resources";
const TIME_MEMBER: &str = "time";
const ENTRIES_MEMBER: &str = "Entries";
const EVENT_ID_MEMBER: &str = "EventId";
const ERROR_CODE_MEMBER: &str = "ErrorCode";
const ERROR_MESSAGE_MEMBER: &str = "ErrorMessage";
const FAILED_ENTRY_COUNT_MEMBER: &str = "FailedEntryCount";

/// How many events one publication carries. Source: `PutEventsRequestEntryList`'s own length
/// (`smithy_query(query="shape",shape="PutEventsRequestEntryList")`, 1..10), which is the list
/// the events of one request are published as.
const MAX_ENTRIES: usize = 10;

/// The sentences a step that did not publish states.
///
/// Where AppSync publishes a wording of its own for the refusal, that wording is what is
/// stated — the refusal of a `time` it could not read is one ([`NOT_IN_TIME_FORMAT_FOR`]).
/// For the rest it publishes none, so those are this emulator's own sentences. What each of
/// them owes the client is the same: it names the rule the request broke, and every one that
/// is about a VALUE of the request carries the member path of that value ([`member_path`]), so
/// a client reads which value to correct out of the sentence. Nothing of one request's own
/// values is written into them.
const NO_EVENT_BUS: &str = "No event bus is configured for the AMAZON_EVENTBRIDGE data source";
const ONE_OPERATION: &str = "An AMAZON_EVENTBRIDGE data source serves the operation";
const NO_EVENTS: &str = "An AMAZON_EVENTBRIDGE request states the events to publish in";
const EVENTS_ARE_A_LIST: &str = "An AMAZON_EVENTBRIDGE request carries a list of events in";
const EVENTS_PER_REQUEST: &str = "One publication carries between 1 and";
const AN_EVENT_IS_AN_OBJECT: &str =
    "An event of an AMAZON_EVENTBRIDGE request is a JSON object, which is not what is carried \
     at";
const A_RESOURCE_IS_AN_ARN: &str =
    "A resource of an event is named by its ARN, which is not what is carried at";
const RESOURCES_ARE_A_LIST: &str =
    "The resources of an event are a list of ARNs, which is not what is carried at";
/// The one sentence here AWS itself publishes: what a `time` that is no RFC 3339 timestamp is
/// refused with, as a fixed opening, the request path of the offending value and a fixed close.
const NOT_IN_TIME_FORMAT_FOR: &str = "The time value is not in correct time format for ";
const USE_RFC3339_FORMAT: &str = ". Please use RFC3339 timestamp format";
const NOT_PUBLISHED: &str = "The events of this field were not published.";
const UNKNOWN_ERROR_CODE: &str = "Unknown";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the members the OWNING service judges per entry — `source`, `detailType` and
    /// `detail` — are carried to the hop as the request states them, blank, absent or of
    /// another JSON form included, so that service decides each entry on its own row. Source:
    /// `PutEventsRequestEntry$Detail`, "If you include event entries in a request that do not
    /// include each of those properties, EventBridge fails that entry".
    #[test]
    fn the_members_the_owning_service_judges_are_carried_as_the_request_states_them() {
        /// What the entry one event is published as must carry: its `Source`, `DetailType` and
        /// `Detail`.
        type Carried = (Option<&'static str>, Option<&'static str>, Option<&'static str>);
        let rows: Vec<(&str, Json, Carried)> = vec![
            (
                "an event stating all three",
                json!({"source": "com.demo", "detailType": "Ok", "detail": {"n": 1}}),
                (Some("com.demo"), Some("Ok"), Some(r#"{"n":1}"#)),
            ),
            (
                "an event whose detailType is blank",
                json!({"source": "com.demo", "detailType": "", "detail": {"n": 1}}),
                (Some("com.demo"), Some(""), Some(r#"{"n":1}"#)),
            ),
            (
                "an event stating no detailType",
                json!({"source": "com.demo", "detail": {"n": 1}}),
                (Some("com.demo"), None, Some(r#"{"n":1}"#)),
            ),
            (
                "an event stating no source",
                json!({"detailType": "Ok", "detail": {"n": 1}}),
                (None, Some("Ok"), Some(r#"{"n":1}"#)),
            ),
            (
                "an event whose source is blank",
                json!({"source": "", "detailType": "Ok", "detail": {"n": 1}}),
                (Some(""), Some("Ok"), Some(r#"{"n":1}"#)),
            ),
            (
                "an event stating no detail",
                json!({"source": "com.demo", "detailType": "Ok"}),
                (Some("com.demo"), Some("Ok"), None),
            ),
            (
                "an event whose detail carries null",
                json!({"source": "com.demo", "detailType": "Ok", "detail": Json::Null}),
                (Some("com.demo"), Some("Ok"), None),
            ),
            (
                "an event whose detail is text rather than an object",
                json!({"source": "com.demo", "detailType": "Ok", "detail": "A-1"}),
                (Some("com.demo"), Some("Ok"), Some("\"A-1\"")),
            ),
            (
                "an event whose detail is a list",
                json!({"source": "com.demo", "detailType": "Ok", "detail": [1, 2]}),
                (Some("com.demo"), Some("Ok"), Some("[1,2]")),
            ),
        ];
        for (case, event, carried) in &rows {
            let requested = json!({"operation": PUT_EVENTS_OPERATION, "events": [event]});
            let read = read_entries(&requested).unwrap_or_else(|refused| {
                panic!("case {case:?}: expected the event to be carried, got {refused:?}")
            });
            let published = read
                .first()
                .unwrap_or_else(|| panic!("case {case:?}: expected one entry, got {read:?}"))
                .published("orders");
            let actual = (
                published.source(),
                published.detail_type(),
                published.detail(),
            );
            assert_eq!(
                actual, *carried,
                "case {case:?}: expected the entry to carry {carried:?}, got {actual:?}"
            );
        }
    }

    /// RULE: one entry per event of the request, in the order the request states them, whatever
    /// any one event states about itself — so an event the owning service will fail keeps its
    /// own index and the events around it are published.
    #[test]
    fn an_event_the_owning_service_will_fail_keeps_its_index() {
        let requested = json!({
            "operation": PUT_EVENTS_OPERATION,
            "events": [
                {"source": "com.demo", "detailType": "One", "detail": {"n": 1}},
                {"source": "com.demo", "detailType": "", "detail": {"n": 2}},
                {"source": "com.demo", "detailType": "Three", "detail": {"n": 3}},
            ],
        });
        let read = read_entries(&requested)
            .unwrap_or_else(|refused| panic!("expected the batch to be carried, got {refused:?}"));
        let types: Vec<Option<String>> = read.iter().map(|entry| entry.detail_type.clone()).collect();
        let expected = vec![
            Some("One".to_string()),
            Some(String::new()),
            Some("Three".to_string()),
        ];
        assert_eq!(
            types, expected,
            "case {:?}: expected the events at the indexes the request states them, got {types:?}",
            "a batch whose middle event states a blank detailType"
        );
    }

    /// RULE: a publication carries between 1 and 10 events; what one entry states about ITSELF
    /// is the owning service's to judge, so an event missing one of its members is carried
    /// rather than refused. Source: `PutEventsRequestEntryList`'s length.
    #[test]
    fn a_request_outside_what_one_publication_carries_is_refused() {
        let event = json!({"source": "com.demo", "detailType": "Ok", "detail": {"n": 1}});
        for (case, events, served) in [
            ("no events at all", json!([]), false),
            ("one event", json!([event.clone()]), true),
            (
                "the most events one publication carries",
                Json::Array(vec![event.clone(); MAX_ENTRIES]),
                true,
            ),
            (
                "one event past that",
                Json::Array(vec![event.clone(); MAX_ENTRIES + 1]),
                false,
            ),
            (
                "an event that states no source",
                json!([{"detailType": "Ok", "detail": {"n": 1}}]),
                true,
            ),
            (
                "an event that states no detailType",
                json!([{"source": "com.demo", "detail": {"n": 1}}]),
                true,
            ),
            (
                "an event that states no detail",
                json!([{"source": "com.demo", "detailType": "Ok"}]),
                true,
            ),
        ] {
            let read = read_entries(&json!({"operation": PUT_EVENTS_OPERATION, "events": events}));
            assert_eq!(
                read.is_ok(),
                served,
                "case {case:?}: expected served={served}, got {read:?}"
            );
        }
    }

    /// RULE: a refusal of a request this data source cannot act on LOCATES the offending
    /// value in the request the step's definition produced, as the member path of that value.
    #[test]
    fn a_refusal_locates_the_offending_member_of_the_request() {
        for (case, events, located) in [
            (
                "a time that is no timestamp",
                json!([{
                    "source": "com.demo", "detailType": "Ok", "detail": {"n": 1},
                    "time": "half past two",
                }]),
                "[events][0][time]",
            ),
            (
                "the second event's time",
                json!([
                    {"source": "com.demo", "detailType": "Ok", "detail": {"n": 1}},
                    {
                        "source": "com.demo", "detailType": "Ok", "detail": {"n": 2},
                        "time": 7,
                    },
                ]),
                "[events][1][time]",
            ),
            (
                "resources that are not a list",
                json!([{
                    "source": "com.demo", "detailType": "Ok", "detail": {"n": 1},
                    "resources": "arn:aws:s3:::a-bucket",
                }]),
                "[events][0][resources]",
            ),
            (
                "a resource that is not an ARN",
                json!([{
                    "source": "com.demo", "detailType": "Ok", "detail": {"n": 1},
                    "resources": [7],
                }]),
                "[events][0][resources]",
            ),
            (
                "an event that is not an object",
                json!(["not-an-event"]),
                "[events][0]",
            ),
        ] {
            let refused = read_entries(&json!({"operation": PUT_EVENTS_OPERATION, "events": events}))
                .expect_err("a request this data source cannot act on is refused");
            assert!(
                refused.contains(located),
                "case {case:?}: expected the refusal to locate {located}, got {refused:?}"
            );
        }
    }

    /// One well-formed event, which the rows below vary the `time` of.
    fn timed(at: Json) -> Json {
        let mut event = json!({"source": "com.demo", "detailType": "Ok", "detail": {"n": 1}});
        if let Some(members) = event.as_object_mut() {
            members.insert(TIME_MEMBER.to_string(), at);
        }
        event
    }

    /// The bus the entry of a row is published onto, which only has to be a name.
    const A_BUS: &str = "default";

    /// RULE: an event's `time` is read as the RFC 3339 timestamp it is — in EVERY form that
    /// standard admits, the `Z` form and a numeric UTC offset alike — and what is published is
    /// the INSTANT the text names, so two texts naming one instant publish one instant.
    ///
    /// The rows differ along what the rule generalises over: which of the four zone forms the
    /// text closes with, the sign and the magnitude of the offset, whether the shift crosses a
    /// date boundary, and whether the civil part carries a fractional second. Each row's
    /// expectation is stated in the `Z` form, read by the library's own reader, so the
    /// assertion compares this reading against an independent one.
    #[test]
    fn every_rfc3339_zone_form_of_a_time_publishes_the_instant_it_names() {
        // (case, the `time` the event states, the same instant in the `Z` form)
        let rows: [(&str, &str, &str); 9] = [
            (
                "a UTC instant closed by Z",
                "2031-01-02T03:04:05Z",
                "2031-01-02T03:04:05Z",
            ),
            (
                "a positive numeric offset in the hh:mm form",
                "2031-01-02T05:04:05+02:00",
                "2031-01-02T03:04:05Z",
            ),
            (
                "a negative numeric offset in the hh:mm form",
                "2031-01-01T19:04:05-08:00",
                "2031-01-02T03:04:05Z",
            ),
            (
                "a zero numeric offset",
                "2031-01-02T03:04:05+00:00",
                "2031-01-02T03:04:05Z",
            ),
            (
                "an offset in the hhmm form",
                "2031-01-02T05:34:05+0230",
                "2031-01-02T03:04:05Z",
            ),
            (
                "an offset in the hh form",
                "2031-01-02T04:04:05+01",
                "2031-01-02T03:04:05Z",
            ),
            (
                "an offset that moves the instant onto the previous day",
                "2031-01-02T02:04:05+05:30",
                "2031-01-01T20:34:05Z",
            ),
            (
                "the largest offset the hours field admits",
                "2031-01-03T02:03:05+23:59",
                "2031-01-02T02:04:05Z",
            ),
            (
                "an offset beside a fractional second",
                "2031-01-02T05:04:05.250+02:00",
                "2031-01-02T03:04:05.250Z",
            ),
        ];
        for (case, stated, named) in rows {
            let read = read_entries(&json!({
                "operation": PUT_EVENTS_OPERATION,
                "events": [timed(json!(stated))],
            }));
            let entries = read.unwrap_or_else(|refused| {
                panic!("case {case:?}: expected {stated:?} to be accepted, got {refused:?}")
            });
            let expected = ::aws_smithy_types::DateTime::from_str(
                named,
                ::aws_smithy_types::date_time::Format::DateTime,
            )
            .unwrap_or_else(|error| panic!("case {case:?}: {named:?} is the Z form ({error})"));
            let at = entries[0]
                .time
                .unwrap_or_else(|| panic!("case {case:?}: expected {stated:?} to name an instant"));
            assert_eq!(
                at, expected,
                "case {case:?}: expected {stated:?} to name the instant {named:?}, got {:?}",
                ::service_common::date_time_json::date_time_text(&at)
            );
            // And that instant is what EventBridge is handed, so the envelope it delivers
            // carries the same instant rather than the text's own local reading.
            let published = entries[0].published(A_BUS);
            assert_eq!(
                published.time(),
                Some(&expected),
                "case {case:?}: expected the published entry to carry {named:?}, got {:?}",
                published.time()
            );
        }
        // An event stating no time at all publishes none, which leaves the instant to the bus.
        for (case, stated) in [("no time member", None), ("a null time", Some(Json::Null))] {
            let mut event = json!({"source": "com.demo", "detailType": "Ok", "detail": {"n": 1}});
            if let (Some(members), Some(value)) = (event.as_object_mut(), stated) {
                members.insert(TIME_MEMBER.to_string(), value);
            }
            let entries =
                read_entries(&json!({"operation": PUT_EVENTS_OPERATION, "events": [event]}))
                    .unwrap_or_else(|refused| panic!("case {case:?}: expected it read, {refused:?}"));
            assert!(
                entries[0].time.is_none(),
                "case {case:?}: expected no instant to be published, got {:?}",
                entries[0].time
            );
        }
    }

    /// RULE: a `time` that names no instant in ANY form RFC 3339 admits is refused with the
    /// sentence AWS words that refusal in — the fixed text, the path of the offending value
    /// from the request's own root, and the fixed close — and nothing else.
    ///
    /// The rows differ along the way the value fails to name an instant: text of another
    /// shape entirely, a partial timestamp, a zone field out of range, a JSON type that is no
    /// string at all, and which event of the request carries it.
    #[test]
    fn a_time_naming_no_instant_is_refused_in_the_words_aws_states() {
        let good = json!({"source": "com.demo", "detailType": "Ok", "detail": {"n": 1}});
        // (case, the events of the request, the index the refusal names)
        let rows: Vec<(&str, Vec<Json>, usize)> = vec![
            ("text that is no timestamp at all", vec![timed(json!("half past two"))], 0),
            ("an empty string", vec![timed(json!(""))], 0),
            ("a date with no time part", vec![timed(json!("2031-01-02"))], 0),
            ("epoch seconds as text", vec![timed(json!("1767225600"))], 0),
            (
                "an offset whose hours field is past the range",
                vec![timed(json!("2031-01-02T03:04:05+24:00"))],
                0,
            ),
            (
                "an offset whose minutes field is past the range",
                vec![timed(json!("2031-01-02T03:04:05+01:60"))],
                0,
            ),
            ("a time that is a number", vec![timed(json!(1_767_225_600_u64))], 0),
            ("a time that is a boolean", vec![timed(json!(true))], 0),
            (
                "a time that is an object",
                vec![timed(json!({"at": "2031-01-02T03:04:05Z"}))],
                0,
            ),
            (
                "the time of the second event of the request",
                vec![good.clone(), timed(json!("half past two"))],
                1,
            ),
            (
                "the time of the third event of the request",
                vec![good.clone(), good.clone(), timed(json!("yesterday"))],
                2,
            ),
        ];
        for (case, events, index) in rows {
            let refused = read_entries(&json!({
                "operation": PUT_EVENTS_OPERATION,
                "events": events,
            }))
            .expect_err("a time naming no instant is refused");
            let expected = format!(
                "The time value is not in correct time format for $[events][{index}][time]. \
                 Please use RFC3339 timestamp format"
            );
            assert_eq!(
                refused, expected,
                "case {case:?}: expected {expected:?}, got {refused:?}"
            );
        }
    }
}
