Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: opensearchmemory.search-events-actor-and-session-fields-in-query-rejected opensearchmemory.search-events-event-ids-terms-over-ten-rejected
Issue-Shape-Id: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Key: opensearchmemory.search-events-actor-and-session-fields-in-query-rejected|run#26|AssertionError|assert got == ("ValidationException", "nonFilterableField", 400, message), (
Issue-Key: opensearchmemory.search-events-event-ids-terms-over-ten-rejected|run#25|AssertionError|assert got == ("ValidationException", "queryBodyTooLarge", 400, message), (
Issue-Finder-Service: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Trace-Services: com.amazonaws.opensearchmemory#OpenSearchMemory
Issue-Commit: 5564fca93b1ffe265b561bb26970c6e49836ff89

# opensearchmemory: SearchEvents query-validation refusals carry the wrong ValidationException message text (non-filterable actor/session field, and the event_ids terms limit)

> _Note: this issue was identified against the code base at commit `5564fca93b1ffe265b561bb26970c6e49836ff89`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SearchEvents

## Description
Two net-new root causes, both in the ValidationException message SearchEvents produces when it refuses a query clause. In both cases the error code (ValidationException), the `reason` member and the HTTP status (400) already match AWS; only the message text diverges, and an error message is a requirement. Both are grounded in checks that got past CreateSpace/GetSpace and exercised SearchEvents end to end, so these are independent of the open issue 20261228T102558Z-opensearchmemory-a-space-createspace-just-minted-is-never.md (which owns the two ListEvents checks that never reached ACTIVE).

Cause 1 of 2: the refusal of a query filter on an actor or session field uses the emulator's own wording instead of AWS's. Failing check: opensearchmemory.search-events-actor-and-session-fields-in-query-rejected.
AWS: Smithy (services/service-com-amazonaws-opensearchmemory-opensearchmemory/smithy-model/com-amazonaws-opensearchmemory-opensearchmemory.json) — SearchEventsInput.query is documented "You can't use actor and session fields here. Use the top-level actorId and sessionIds", SearchEventsInput.actorId "a query that references system_metadata.actor_id fails with ValidationException (reason nonFilterableField)" and sessionIds the same for system_metadata.session_id; ValidationExceptionReason value nonFilterableField is documented "The query or sort uses a field that can't be used there, such as an actor or session field"; ValidationException is httpError 400. The model fixes the code, the reason and the status but not the message wording, so the message is recorded behavior only: AWS answers HTTP 400 ValidationException, reason nonFilterableField, message "Field '<field>' cannot be referenced from within query or sort; scope by actor or session with the top-level actorId / sessionIds parameters instead." Fixed text: "Field '", then "' cannot be referenced from within query or sort; scope by actor or session with the top-level actorId / sessionIds parameters instead." Variable part: <field>, the dotted field path taken verbatim from the clause in the request's `query` document (system_metadata.actor_id or system_metadata.session_id in the recording; any non-filterable actor/session field in general). Note that AWS words one message covering BOTH query and sort placement.
Emulator: answers the same code, the same reason nonFilterableField and the same 400, but with the message "The field <field> can't be used in a query. Use the top-level actorId and sessionIds to filter by actor and session." — the field is not quoted, the sentence is split in two, and the second sentence is the plane-specific narrowing hint rather than AWS's single scope-by clause.
Why: a client that matches on, logs or surfaces the validation message — the only member that says WHICH field was refused in prose, since fieldList is absent — sees text that never appears in AWS. Assertions, log-scrapers and user-facing error surfaces written against AWS break, and support tooling cannot correlate the emulator's message with the documented one.
Fix: the message builder for the non-filterable-field refusal in the query language's validation (crate::state::search), not the handler: it must emit AWS's single-sentence wording with the field path quoted, for both the query and the sort placement.

Cause 2 of 2: the refusal of a `terms` clause on event_ids that lists more than 10 IDs uses the emulator's own wording. Failing check: opensearchmemory.search-events-event-ids-terms-over-ten-rejected.
AWS: Smithy — SearchEventsInput.query, "A terms clause on event_ids can list up to 10 event IDs. More IDs fail with ValidationException (reason queryBodyTooLarge)"; ValidationExceptionReason queryBodyTooLarge is documented as the size/count-limit reason; ValidationException is httpError 400. Again the model fixes code/reason/status but not wording, so the message is recorded behavior only: AWS answers HTTP 400 ValidationException, reason queryBodyTooLarge, message "terms list has <n> values; at most <limit> are allowed." Fixed text: "terms list has ", " values; at most ", " are allowed." Variable parts: <n>, the number of values in the offending terms list as sent in the request, and <limit>, the applicable bound (10 for a terms clause on event_ids in SearchEvents).
Emulator: same code, same reason queryBodyTooLarge, same 400, but the message "A terms query on event_ids lists at most 10 event IDs, but this one lists 11." — it names the clause type and the field, inverts the order of limit and actual, and uses a different sentence shape from AWS's generic terms-list message.
Why: same client impact as cause 1 — code and reason agree, so only the message distinguishes the failure for a human or a matcher, and the emulator's text is one no AWS client has ever seen. A client that parses the count out of the message (the number of values it sent vs the allowed limit) reads them out of a different template.
Fix: the message builder for the terms/ids count refusal in the query language's validation (crate::state::search), which must emit AWS's generic "terms list has <n> values; at most <limit> are allowed." shape for the event_ids bound as well.

Traces: opensearchmemory.search-events-actor-and-session-fields-in-query-rejected (cause 1), opensearchmemory.search-events-event-ids-terms-over-ten-rejected (cause 2). Code sites for the two messages: services/service-com-amazonaws-opensearchmemory-opensearchmemory/src/state/search.rs lines 606-615 (non_filterable) and lines 1051-1063 (the event_ids terms bound, MAX_EVENT_ID_TERMS at line 83), reached from .../src/ops/search_events.rs line 222 (search::parse_query); the sort-side counterpart is at .../src/state/search.rs lines 1589-1592.

## Evidence
Cause 1 — SearchEvents with query {"bool": {"must": [{"match": {"text": <term>}}], "filter": [{"term": {"system_metadata.actor_id": <actor>}}]}} (and the same with system_metadata.session_id):
Expected (AWS, recorded): (Error.Code, reason, HTTPStatusCode, Error.Message) == ("ValidationException", "nonFilterableField", 400, "Field 'system_metadata.actor_id' cannot be referenced from within query or sort; scope by actor or session with the top-level actorId / sessionIds parameters instead.")
Actual (emulator): ("ValidationException", "nonFilterableField", 400, "The field system_metadata.actor_id can't be used in a query. Use the top-level actorId and sessionIds to filter by actor and session.")
Replay output:
  File "check_opensearchmemory_search_events_actor_and_session_fields_in_query_rejected.py", line 156, in run
    assert got == ("ValidationException", "nonFilterableField", 400, message)
  AssertionError: a filter on system_metadata.actor_id was refused as ('ValidationException', 'nonFilterableField', 400, "The field system_metadata.actor_id can't be used in a query. Use the top-level actorId and sessionIds to filter by actor and session.")
Everything else in that check passed: the space reached ACTIVE, CreateEvent stored the actor/session, the unfiltered and metadata-filtered searches scoped correctly, and the refusal's code, reason and status are right. Only the message text diverges. In the expected message, 'system_metadata.actor_id' is the variable part (the field path from the request); the rest is fixed text.

Cause 2 — SearchEvents with query {"bool": {"must": [{"match": {"text": <term>}}], "filter": [{"terms": {"event_ids": [<11 ids>]}}]}}:
Expected (AWS, recorded): ("ValidationException", "queryBodyTooLarge", 400, "terms list has 11 values; at most 10 are allowed.")
Actual (emulator): ("ValidationException", "queryBodyTooLarge", 400, "A terms query on event_ids lists at most 10 event IDs, but this one lists 11.")
Replay output:
  File "check_opensearchmemory_search_events_event_ids_terms_over_ten_rejected.py", line 140, in run
    assert got == ("ValidationException", "queryBodyTooLarge", 400, message)
  AssertionError: a terms filter on 11 event ids was refused as ('ValidationException', 'queryBodyTooLarge', 400, 'A terms query on event_ids lists at most 10 event IDs, but this one lists 11.')
The preceding 10-ID filter was accepted and returned exactly the listed event, so the bound itself (10) is right; in the expected message "11" is the count of values in the request's terms list and "10" is the applicable limit — both variable — and "terms list has ", " values; at most ", " are allowed." are its fixed text.

## Steps to Reproduce
1. CreateSpace(name=<any name matching the service's name pattern>, tags=[{key: "sim2real", value: <any>}]) and poll GetSpace until status is ACTIVE.
2. CreateEvent(spaceId=<that space>, actorId=<actor>, sessionId=<session>, infer=false, payload=<a conversational payload containing a distinctive term>), and poll SearchEvents with {"match": {"text": <that term>}} until the event is searchable.
3. Cause 1: call SearchEvents(spaceId=<space>, actorId=<actor>, sessionIds=[<session>], maxResults=10, query={"bool": {"must": [{"match": {"text": <term>}}], "filter": [{"term": {"system_metadata.actor_id": <actor>}}]}}). Observe HTTP 400 ValidationException with reason nonFilterableField, but message "The field system_metadata.actor_id can't be used in a query. Use the top-level actorId and sessionIds to filter by actor and session." instead of AWS's "Field 'system_metadata.actor_id' cannot be referenced from within query or sort; scope by actor or session with the top-level actorId / sessionIds parameters instead." Repeat with system_metadata.session_id for the same divergence.
4. Cause 2: call SearchEvents(... query={"bool": {"must": [{"match": {"text": <term>}}], "filter": [{"terms": {"event_ids": [<11 event id strings>]}}]}}). Observe HTTP 400 ValidationException with reason queryBodyTooLarge, but message "A terms query on event_ids lists at most 10 event IDs, but this one lists 11." instead of AWS's "terms list has 11 values; at most 10 are allowed." (the same call with 10 IDs is accepted, as AWS does).

Equivalently, replay opensearchmemory.search-events-actor-and-session-fields-in-query-rejected and opensearchmemory.search-events-event-ids-terms-over-ten-rejected.
