// SPDX-License-Identifier: CC0-1.0

//! The SYSTEM LOG of ONE interactive session: the document it is, the address it is
//! downloaded from, and what a fetch of that address answers.
//!
//! `GetSystemLogsForSession` "Retrieves the system logs for an interactive session" and
//! answers one member, `SystemLogsUrl` — "The URL to download the system logs for the
//! session". So the operation hands out a DOWNLOAD LOCATION rather than the log itself, and
//! the three halves of that live here:
//!
//! * WHAT the log holds ([`SessionEntry::system_log`]): the session's own record, rendered —
//!   the runtime its create asked for, the status the session is in and since when, and the
//!   statements its runtime took up with the state each came to rest in. Every line is read
//!   off the stored record ([`SessionEntry`]), so the log cannot report anything the session's
//!   own reads (`GetSession`, `GetStatement`) do not also report, and a session nothing has
//!   been run on has the lines its provisioning wrote and no others. The CODE a statement
//!   submitted is not written out — its size is — because what a statement wrote is the
//!   statement's own output (`StatementOutput$Data`), which `GetStatement` reports.
//! * WHERE it is downloaded from ([`session_system_logs_url`]): an address PRESIGNED against
//!   this emulator's own signer for [`SESSION_LOGS_URL_VALIDITY`], so a caller that follows it
//!   reaches the emulator that answered rather than an address nothing serves, and the address
//!   stops working once that validity has passed. It names the Region and the session it is
//!   the log of, which together are the whole address of a session
//!   ([`ComAmazonawsGlueAwsglueState::sessions`]), so no two sessions share one address and
//!   two reads of one session's logs hand out the same location.
//! * WHAT a fetch of that address answers ([`session_system_log_at_address`]): the log of the
//!   session the address names, as of the instant it is fetched — so what a client downloads
//!   is this emulator's own record of that session and never a document invented for the
//!   download. An address naming a session this endpoint no longer holds answers nothing, and
//!   the route that serves it reports that as a location with nothing at it
//!   ([`crate::service::session_system_logs`]).
//!
//! Nothing here writes: the log is a projection of the session's record, so handing out its
//! address and serving it leave the store exactly as the next caller would have found it. The
//! statuses the CLOCK had already made due are materialised on a COPY of the record when a
//! fetch renders it, which is the same thing a read of the session reports
//! ([`SessionEntry::settle_if_due`]) and changes nothing stored.

use super::*;

/// The path segment the addresses of ONE session's own documents are served under, below the
/// kind of log it is for a log ([`session_system_logs_path`]) and below the Region for the
/// other documents of a session.
pub const SESSION_LOGS_PATH_PREFIX: &str = "sessions";

/// The path segment the LOGS of one resource are served under, below the address of the
/// resource itself — a session's Region and id here, and a job run's Region, job name and run
/// id for the log of a run ([`super::job_run_logs`]).
pub const LOGS_PATH_SEGMENT: &str = "logs";

/// The path segment the SYSTEM log of one resource is served at: Glue publishes a session's
/// logs in two kinds — the system logs this operation answers for, and the output a statement
/// itself wrote, which the statement reports — so the kind is part of the address.
pub const SYSTEM_LOG_PATH_SEGMENT: &str = "system";

/// The media type the system log is served as: the document [`SessionEntry::system_log`]
/// renders is lines of text, which is the media type the object a caller downloads from the
/// address this service hands out carries — plain text, with no parameter beside it.
pub const SYSTEM_LOGS_MEDIA_TYPE: &str = "text/plain";

/// How long an address this service hands out for a session's system logs stays valid.
///
/// A CHOSEN bound: Glue publishes no validity for `SystemLogsUrl`, so this is the span this
/// emulator signs the download location for — long enough for a caller to follow the URL the
/// call answered with, and short enough that one cached or shared stops working rather than
/// serving a session's logs for ever.
pub const SESSION_LOGS_URL_VALIDITY: Duration = Duration::from_secs(60 * 60);

/// The path, on this emulator, the system log of the session `session_id` of `region` is
/// served at. Decoded, as the signer takes it, and read back by the route that serves it
/// ([`session_in_system_logs_path`]).
///
/// Below the kind of log it is ([`SYSTEM_LOG_PATH_SEGMENT`]) the path NAMES the session it is
/// the log of, as the location of a session's system log is laid out —
/// `sessions/<session id>`, the same way a job run's log names its run
/// ([`super::job_run_logs`]). A client that holds a session's id can
/// therefore build the location of its log, and one that downloaded an object can read back
/// which session it is the log of.
///
/// The Region is part of the path because it is part of a session's address: a session is
/// served only through the endpoint that created it, so two Regions may each hold a session
/// under one id and each of those has a log of its own. It stands ABOVE the kind of log, so
/// what the kind holds is the session's own address and nothing else.
#[must_use]
pub fn session_system_logs_path(region: &str, session_id: &str) -> String {
    format!(
        "/{region}/{LOGS_PATH_SEGMENT}/{SYSTEM_LOG_PATH_SEGMENT}/{SESSION_LOGS_PATH_PREFIX}/\
         {session_id}"
    )
}

/// The Region and session id whose system log `segments` are the path of, or `None` when they
/// are the path of no system log of this service.
///
/// `segments` are the path's segments percent-DECODED, which is the view the signer built the
/// address from, so an id that had to be encoded names the same session here as in the record.
#[must_use]
pub fn session_in_system_logs_path(segments: &[String]) -> Option<(String, String)> {
    match segments {
        [region, logs, kind, prefix, session_id]
            if prefix == SESSION_LOGS_PATH_PREFIX
                && logs == LOGS_PATH_SEGMENT
                && kind == SYSTEM_LOG_PATH_SEGMENT
                && !region.is_empty()
                && !session_id.is_empty() =>
        {
            Some((region.clone(), session_id.clone()))
        }
        _ => None,
    }
}

/// The presigned address the system log of the session `session_id` of `region` is downloaded
/// from — what `GetSystemLogsForSessionResponse$SystemLogsUrl` reports.
///
/// Query-signed by this emulator's own signer for [`SESSION_LOGS_URL_VALIDITY`]: a caller that
/// follows it reaches the emulator that answered — the route that serves it is
/// [`crate::service::session_system_logs`] — and the address carries the instant it was signed
/// and how long it stays valid, so it expires rather than serving a log for ever.
///
/// `None` when the request cannot be signed, which the answering call reports as its modelled
/// server error rather than an address that verifies nowhere.
#[must_use]
pub fn session_system_logs_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    session_id: &str,
) -> Option<String> {
    let path = session_system_logs_path(region, session_id);
    let request = ::smithy_server_runtime::SignedUrlRequest::new(
        ::http::Method::GET,
        ctx.identity().signing_name(),
        &path,
    );
    match ctx.url_signer().sign(request, SESSION_LOGS_URL_VALIDITY) {
        Ok(url) => Some(url.as_str().to_string()),
        Err(error) => {
            ::tracing::warn!(
                error = ?error,
                "a Glue session's system logs URL could not be presigned",
            );
            None
        }
    }
}

/// The system log a fetch of the address of the session `session_id` of `region` answers at
/// `now`, or `None` where this emulator holds no such session.
///
/// Read out of the one store every session-addressed operation reads, so what a client
/// downloads cannot disagree with what `GetSession` and `GetStatement` report. The statuses the
/// clock had already made due are materialised on a COPY of the record, so the log reports what
/// the clock had reached and the fetch itself writes nothing.
#[must_use]
pub fn session_system_log_at_address<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    region: &str,
    session_id: &str,
    now: SystemTime,
) -> Option<String> {
    let state = super::service_state(engine)?;
    let mut session = {
        let store = state.lock();
        store.session(region, session_id)?.clone()
    };
    session.settle_if_due(now);
    session.settle_due_statements(now);
    Some(session.system_log())
}

/// The severity a log line carries, as a Spark runtime's own logs write it: what a line
/// reports happened, and what reports a failure. Shared with the other system log this
/// service serves ([`super::job_run_logs`]), so every log it hands out an address for is
/// written the same way.
pub(super) const LOG_LEVEL_INFO: &str = "INFO";
/// See [`LOG_LEVEL_INFO`].
pub(super) const LOG_LEVEL_ERROR: &str = "ERROR";

/// The component a log line comes from: the part of the session's runtime that brings the
/// environment up and down, and the part that actions the statements submitted to it.
const SESSION_LOG_SOURCE: &str = "SessionManager";
/// See [`SESSION_LOG_SOURCE`].
const STATEMENT_LOG_SOURCE: &str = "StatementRunner";

/// One line of a system log: the instant it reports, its severity, the component it came from
/// and what it says. The one rendering of a line, for every system log this service serves.
pub(super) fn log_line(at: SystemTime, level: &str, source: &str, message: &str) -> String {
    format!("{} {level} {source}: {message}", log_instant(at))
}

/// An instant as a log line states it: the ISO 8601 form at the resolution this service states
/// an instant to ([`to_date_time`], whole milliseconds), so a line's time and the same instant
/// reported by `GetSession` name one moment.
///
/// Shared with the other documents this service renders off a stored record
/// ([`super::session_dashboard`], [`super::job_run_logs`]), so they all state one instant the
/// same way.
pub(super) fn log_instant(at: SystemTime) -> String {
    to_date_time(at)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_default()
}

impl SessionEntry {
    /// This session's SYSTEM LOG: one line per thing its own record says happened, oldest
    /// first.
    ///
    /// Rendered from the stored record and nothing else — the runtime the create asked for,
    /// the status the session is in and the instant it entered it ([`Self::status_since`]), and
    /// each statement its runtime took up with the state it reached — so two renderings of one
    /// unchanged record are one document, and a statement or a status the record does not carry
    /// is reported by no line.
    #[must_use]
    pub fn system_log(&self) -> String {
        let mut lines = vec![log_line(
            self.created_on,
            LOG_LEVEL_INFO,
            SESSION_LOG_SOURCE,
            &format!(
                "session {} created, provisioning a Spark runtime ({})",
                self.id,
                self.requested_runtime().join(", ")
            ),
        )];
        lines.push(log_line(
            self.status_since,
            if self.status == SESSION_STATUS_FAILED {
                LOG_LEVEL_ERROR
            } else {
                LOG_LEVEL_INFO
            },
            SESSION_LOG_SOURCE,
            &format!("session {} status {}", self.id, self.status),
        ));
        for statement in &self.statements {
            lines.extend(self.statement_log_lines(statement));
        }
        lines
            .into_iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    }

    /// The runtime this session's create asked for, as the first log line names it: the
    /// members of the record that describe it, each stated only where the record carries one —
    /// so nothing is invented for a create that named no Glue version or no capacity.
    fn requested_runtime(&self) -> Vec<String> {
        let mut requested = vec![format!("sessionType={}", self.session_type)];
        if let Some(glue_version) = &self.glue_version {
            requested.push(format!("glueVersion={glue_version}"));
        }
        if let Some(worker_type) = &self.worker_type {
            requested.push(format!("workerType={worker_type}"));
        }
        if let Some(number_of_workers) = self.number_of_workers {
            requested.push(format!("numberOfWorkers={number_of_workers}"));
        }
        if let Some(max_capacity) = self.max_capacity {
            requested.push(format!("maxCapacity={max_capacity}"));
        }
        requested
    }

    /// The lines ONE statement of this session contributes: that its runtime was given the
    /// statement, and the state that statement reached — plus, for one that raised, the error
    /// its execution reported.
    ///
    /// A statement still in flight contributes the state it is in now, stamped at the instant
    /// the runtime took its code up, because that is the last thing the record says happened
    /// to it.
    fn statement_log_lines(&self, statement: &StatementEntry) -> Vec<String> {
        let mut lines = vec![log_line(
            statement.started_on,
            LOG_LEVEL_INFO,
            STATEMENT_LOG_SOURCE,
            &format!(
                "statement {} submitted to session {} ({} characters of code)",
                statement.id,
                self.id,
                statement.code.chars().count()
            ),
        )];
        let (at, level) = match statement.completed_on {
            Some(completed_on) => (
                completed_on,
                match statement.outcome {
                    Some(StatementOutcome::Errored { .. }) => LOG_LEVEL_ERROR,
                    _ => LOG_LEVEL_INFO,
                },
            ),
            None => (
                statement.executing_since.unwrap_or(statement.started_on),
                LOG_LEVEL_INFO,
            ),
        };
        lines.push(log_line(
            at,
            level,
            STATEMENT_LOG_SOURCE,
            &format!("statement {} state {}", statement.id, statement.state),
        ));
        if let Some(StatementOutcome::Errored { name, value, .. }) = &statement.outcome {
            lines.push(log_line(
                at,
                LOG_LEVEL_ERROR,
                STATEMENT_LOG_SOURCE,
                &format!("statement {} raised {name}: {value}", statement.id),
            ));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address of a session's system log NAMES the session it is the log of under the kind
    /// of log it is — `sessions/<session id>` — and the route that serves it reads back exactly
    /// the Region and session the signer wrote; a path that is no session log of this service
    /// resolves to no session.
    ///
    /// The rows differ along what the rule generalises over: the Region and the form of the
    /// session's id.
    #[test]
    fn the_address_of_a_session_log_names_the_session_under_the_system_segment() {
        let cases: &[(&str, &str, &str)] = &[
            ("a plain id", "us-east-1", "s-0123"),
            ("another Region", "eu-west-2", "s-0456"),
            ("an id carrying a space", "us-east-1", "session one"),
        ];
        for (case, region, session_id) in cases {
            let path = session_system_logs_path(region, session_id);
            let segments: Vec<String> = path
                .trim_start_matches('/')
                .split('/')
                .map(str::to_string)
                .collect();
            let at = segments
                .iter()
                .position(|segment| segment == SYSTEM_LOG_PATH_SEGMENT)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the path names the kind of log it is, got {path:?}")
                });
            assert_eq!(
                segments[at + 1..],
                [SESSION_LOGS_PATH_PREFIX.to_string(), (*session_id).to_string()],
                "case {case:?}: the address names the session it is the log of, got {path:?}"
            );
            assert_eq!(
                session_in_system_logs_path(&segments),
                Some(((*region).to_string(), (*session_id).to_string())),
                "case {case:?}: the route reads back the session the signer wrote, got {path:?}"
            );
        }
        let not_a_log: Vec<Vec<String>> = vec![
            Vec::new(),
            vec!["us-east-1", "logs", "system", "jobs", "nightly"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            vec!["us-east-1", "logs", "system", "sessions", ""]
                .into_iter()
                .map(str::to_string)
                .collect(),
            vec!["us-east-1", "logs", "driver", "sessions", "s-1"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        ];
        for segments in not_a_log {
            let resolved = session_in_system_logs_path(&segments);
            assert!(
                resolved.is_none(),
                "case {segments:?}: expected no session, got {resolved:?}"
            );
        }
    }
}
