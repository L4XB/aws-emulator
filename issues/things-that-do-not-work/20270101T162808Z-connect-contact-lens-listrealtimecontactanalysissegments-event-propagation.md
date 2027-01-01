Issue-Severity: MEDIUM
Issue-Gap-Class: event-propagation
Issue-Finder-Service: com.amazonaws.connectcontactlens#AmazonConnectContactLens
Issue-Commit: 6b18b3bf055907a8337bdbe8d6182cc66c198ba7

# Nothing outside the crate's own tests ever produces an analysis segment, so the assembled emulator can only ever answer ResourceNotFoundException

_Filed: 2027-01-01T16:28:08Z_
_Operation: ListRealtimeContactAnalysisSegments | Class: event-propagation_

> _Note: this issue was identified against the code base at commit `6b18b3bf055907a8337bdbe8d6182cc66c198ba7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListRealtimeContactAnalysisSegments` is implemented as a pure reporter over `crate::state`: the only code paths that create a session or append a segment are the in-process seeding hooks `put_session` / `append_segments` / `complete_session` / `put_rule_tags` on the state struct. The crate's own state module names the producer it expects for those hooks — "a test today, the Amazon Connect emulator's contact flow later" — and that second half was never wired: a repo-wide search finds NO caller of any seeding hook outside this crate's `tests/` tree (and Amazon Connect's own `ListRealtimeContactAnalysisSegmentsV2` is still an unmodified 501 scaffold, so no segment is produced there either).

The consequence is that over the assembled `MultiServiceRouter` — where `core/router/src/lib.rs:371` registers this service beside the Amazon Connect emulator — a client that creates an instance, starts a contact and then reads its real-time analysis gets the handler's fixed 404 for every contact that has ever existed, with no sequence of public API calls able to produce a different answer. Every segment-shaped behaviour the handler implements (paging, the 24-hour retention window, the `ListFilter` tag-based admission of categories) is therefore unreachable except from this crate's unit/integration tests; the one end-to-end router test that drives the two services together only ever observes the 404 branch.

This is the producing half of the primary resource's lifecycle: state that a handler reports but that no wire-reachable path ever writes.

## Evidence

The crate names the producer it expects and admits only a test drives it today — `services/service-com-amazonaws-connectcontactlens-amazonconnectcontactlens/src/state.rs:5-16`:

    //! Contact Lens has NO public write API. The real-time analysis segments of a contact
    //! are produced by Amazon Connect's voice analysis while the call runs, and
    //! `ListRealtimeContactAnalysisSegments` only *reports* them. The create side of the
    //! lifecycle therefore lives here, as an in-process seeding API on the state struct
    //! ([`...::put_session`],
    //! [`...::append_segments`],
    //! [`...::complete_session`],
    //! [`...::put_rule_tags`])
    //! which the producing side — a test today, the Amazon Connect emulator's contact flow
    //! later — drives through the one shared engine.

The handler restates the same split — `src/ops/list_realtime_contact_analysis_segments.rs:5-8`:

    //! Reports one page of the analysis segments stored for a contact's real-time analysis
    //! session. This operation is a REPORTER: the segments are produced by Amazon Connect's
    //! voice analysis and written through the seeding API on [`crate::state`], never by this
    //! handler.

That the producing side is absent: a repo-wide grep for `put_session|append_segments|AnalysisSession` returns, for this service, ONLY test call sites — `tests/all/realtime_contact_analysis_segments.rs:104` (`.put_session(session)`), `:1333` (`.append_segments(&key, (2..5).map(transcript_segment))`) and `tests/all/refusal_stages.rs:136` (`.put_session(AnalysisSession::new(instance, contact).completed(true))`). No `src/` file in any crate of the repo calls them, and Amazon Connect's own segment API is still a scaffold: `services/service-com-amazonaws-connect-amazonconnectservice/src/ops/list_realtime_contact_analysis_segments_v2.rs:188`:

    Err(crate::scaffolded::Scaffolded::not_implemented("ListRealtimeContactAnalysisSegmentsV2"))

What a client therefore sees over the assembled router — `core/router/tests/all/connect_contact_lens_sample_flow_contact_analysis.rs:14-17`, the only end-to-end test that drives both services:

    //! 3. Contact Lens answers `ListRealtimeContactAnalysisSegments` for a contact with no
    //!    real-time analysis with its modelled `ResourceNotFoundException` (HTTP 404) and the
    //!    one fixed sentence, while the contact is open, after it is stopped, and with a
    //!    well-formed page token this service never issued;

against the handler's only non-seeded answer — `src/ops/list_realtime_contact_analysis_segments.rs:548-555`:

    let Some(session) = state.session(&key) else {
        return Err(
            ListRealtimeContactAnalysisSegmentsErrorModeled::ResourceNotFoundException(
                not_found(),
            )
            .into(),
        );
    };

Test coverage: every segment-returning test in `tests/all/realtime_contact_analysis_segments.rs` (e.g. `pagination_returns_every_stored_segment_exactly_once:194`, `a_list_filter_admits_only_the_categories_its_rule_tags_meet:1505`, `a_filtered_read_pages_over_the_admitted_segments_and_changes_nothing:1996`) reaches the success path ONLY by calling `state::put_session` in-process; no test reaches it through the wire path a client takes.

## Steps to Reproduce

1. Build the assembled router (`core/router/src/lib.rs:371` registers `service_com_amazonaws_connectcontactlens_amazonconnectcontactlens::EmulatedService`).
2. Through the Amazon Connect emulator, create an instance, wait for ACTIVE, look up a sample CONTACT_FLOW and start a contact on it — exactly the flow `core/router/tests/all/connect_contact_lens_sample_flow_contact_analysis.rs` drives.
3. POST `/realtime-contact-analysis/analysis-segments` with that `InstanceId` and the returned `ContactId`, signed for `connect`.
4. Observe HTTP 404 `ResourceNotFoundException` / "Real-time contact analysis not found." — and note there is no further API call, on this service or on Amazon Connect, that makes a later read return a segment: grep the repo for `put_session|append_segments|complete_session` and every hit outside `src/state.rs` itself is in a `tests/` file.
5. Contrast with the in-process path the suite uses (`tests/all/realtime_contact_analysis_segments.rs:100-105`), which reaches the served page only by locking the engine state and calling the seeding hook directly.
