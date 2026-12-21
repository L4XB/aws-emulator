Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.batch-create-memory-records-string-list-member-over-64-chars-rejected bedrock-agentcore.batch-update-memory-records-string-list-member-over-64-chars-rejected bedrock-agentcore.memory-record-metadata-list-member-over-64-chars-refused bedrock-agentcore.browser-proxy-bypass-pattern-at-253-chars-starts-session-254-refused bedrock-agentcore.browser-proxy-domain-pattern-over-253-characters-rejected bedrock-agentcore.batch-record-expiry-of-thirty-days-rejected bedrock-agentcore.create-event-over-ten-megabytes-rejected bedrock-agentcore.create-event-past-ten-megabytes-rejected bedrock-agentcore.create-event-json-payload-over-102400-bytes-rejected bedrock-agentcore.create-event-message-text-over-length-bound-rejected bedrock-agentcore.create-event-message-text-over-limit-rejected bedrock-agentcore.create-event-text-over-100000-characters-rejected bedrock-agentcore.create-event-text-limit-applies-per-entry-in-characters bedrock-agentcore.create-event-branch-from-unknown-root-event-rejected bedrock-agentcore.create-event-message-count-over-limit-rejected bedrock-agentcore.list-events-branch-filter-scopes-events-to-the-named-branch bedrock-agentcore.ingest-data-payload-item-of-100-kib-rejected bedrock-agentcore.ingest-data-json-payload-at-or-over-102400-bytes-rejected bedrock-agentcore.ingest-data-refuses-payload-of-exactly-102400-bytes bedrock-agentcore.ingest-data-combined-payload-over-limit-rejected bedrock-agentcore.ingest-data-combined-payload-reaching-100-kib-rejected bedrock-agentcore.ingest-data-into-memory-without-strategy-rejected bedrock-agentcore.ingest-data-without-long-term-strategy-rejected bedrock-agentcore.ingest-data-rejected-until-memory-gains-a-strategy bedrock-agentcore.ingest-data-leaves-no-short-term-event-or-session bedrock-agentcore.list-memory-records-unindexed-key-filter-rejected bedrock-agentcore.list-memory-records-filter-on-unindexed-key-refused-indexed-key-selects bedrock-agentcore.semantic-strategy-extracts-conversation-fact-into-its-own-actor-namespace
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore.batch-create-memory-records-string-list-member-over-64-chars-rejected|run#18|AssertionError|assert (code, message) == (
Issue-Key: bedrock-agentcore.batch-update-memory-records-string-list-member-over-64-chars-rejected|run#16|AssertionError|assert (code, message) == (
Issue-Key: bedrock-agentcore.memory-record-metadata-list-member-over-64-chars-refused|run#15|AssertionError|assert (code, message) == (
Issue-Key: bedrock-agentcore.browser-proxy-bypass-pattern-at-253-chars-starts-session-254-refused|run#16|AssertionError|assert answer == ("ValidationException", expected), f"a 254-character bypass pattern answered {answer!r}"
Issue-Key: bedrock-agentcore.browser-proxy-domain-pattern-over-253-characters-rejected|run#11|AssertionError|assert answer == (
Issue-Key: bedrock-agentcore.batch-record-expiry-of-thirty-days-rejected|_refused#7|AssertionError|raise AssertionError(f"the batch was expected to be refused, AWS answered {out!r}")
Issue-Key: bedrock-agentcore.create-event-over-ten-megabytes-rejected|run#14|AssertionError|raise AssertionError("CreateEvent stored an event past 10 MiB")
Issue-Key: bedrock-agentcore.create-event-past-ten-megabytes-rejected|_refusal#14|AssertionError|raise AssertionError("expected the oversized event to be refused, but CreateEvent accepted it")
Issue-Key: bedrock-agentcore.create-event-json-payload-over-102400-bytes-rejected|_refusal#9|AssertionError|raise AssertionError(f"the request was accepted, but a refusal was expected: {answer!r}")
Issue-Key: bedrock-agentcore.create-event-message-text-over-length-bound-rejected|_error#12|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: bedrock-agentcore.create-event-message-text-over-limit-rejected|_refused#19|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {got!r}")
Issue-Key: bedrock-agentcore.create-event-text-over-100000-characters-rejected|_refusal#8|AssertionError|raise AssertionError(f"the request was accepted, but a refusal was expected: {answer!r}")
Issue-Key: bedrock-agentcore.create-event-text-limit-applies-per-entry-in-characters|_refusal#11|AssertionError|raise AssertionError(f"the request was accepted, but a refusal was expected: {answer!r}")
Issue-Key: bedrock-agentcore.create-event-branch-from-unknown-root-event-rejected|_memory_status_after_create#5|AssertionError|raise AssertionError(f"memory never left CREATING in {budget_s:.0f}s")
Issue-Key: bedrock-agentcore.create-event-message-count-over-limit-rejected|_settled_status#5|AssertionError|raise AssertionError(f"memory still CREATING after {budget_s:.0f}s")
Issue-Key: bedrock-agentcore.list-events-branch-filter-scopes-events-to-the-named-branch|_wait_memory_settled#6|AssertionError|raise AssertionError(f"memory still CREATING after {budget_s:.0f}s")
Issue-Key: bedrock-agentcore.ingest-data-payload-item-of-100-kib-rejected|_refusal#12|AssertionError|raise AssertionError(f"expected the ingest to be refused, it was accepted: {result!r}")
Issue-Key: bedrock-agentcore.ingest-data-json-payload-at-or-over-102400-bytes-rejected|_rejection#12|AssertionError|raise AssertionError(f"the request should have been refused, yet it returned {answer!r}")
Issue-Key: bedrock-agentcore.ingest-data-refuses-payload-of-exactly-102400-bytes|_refusal#15|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {got!r}")
Issue-Key: bedrock-agentcore.ingest-data-combined-payload-over-limit-rejected|_refusal#15|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {result!r}")
Issue-Key: bedrock-agentcore.ingest-data-combined-payload-reaching-100-kib-rejected|_refusal#10|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: bedrock-agentcore.ingest-data-into-memory-without-strategy-rejected|_refused#12|AssertionError|raise AssertionError(f"expected a refusal, got a success: {answer!r}")
Issue-Key: bedrock-agentcore.ingest-data-without-long-term-strategy-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: bedrock-agentcore.ingest-data-rejected-until-memory-gains-a-strategy|_refusal#16|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {got!r}")
Issue-Key: bedrock-agentcore.ingest-data-leaves-no-short-term-event-or-session|run#17|AssertionError|assert _INGEST_SESSION not in sessions, (
Issue-Key: bedrock-agentcore.list-memory-records-unindexed-key-filter-rejected|_refused#18|AssertionError|raise AssertionError(f"the call should have been refused; it returned {out!r}")
Issue-Key: bedrock-agentcore.list-memory-records-filter-on-unindexed-key-refused-indexed-key-selects|_rejection#17|AssertionError|raise AssertionError(f"filtering on an unindexed key returned {len(page['memoryRecordSummaries'])} records")
Issue-Key: bedrock-agentcore.semantic-strategy-extracts-conversation-fact-into-its-own-actor-namespace|run#11|AssertionError|assert not assistant_only, (
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# bedrock-agentcore: 9 net-new memory data-plane causes — list-member constraint messages are per-element, CreateEvent/IngestData size and strategy limits are unenforced, record expiry below the floor is accepted, ListMemoryRecords ignores the index, memories linger in CREATING, and extraction writes placeholder text

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEvent

## Description
Nine independent root causes in the AgentCore memory data plane.

Cause 1 of 9: a constraint violation on a member of a LIST is reported at the element path with the single violated constraint, instead of AWS's list path with the aggregated constraint set.
AWS: Smithy — StringListMemberValue is @length(min 1, max 64) @pattern ^[a-zA-Z0-9\s._:/=+@-]*$; domainPatterns members are @length(min 1, max 253) with the hostname pattern. AWS reports such a violation once, at the LIST member path, with every constraint of the element shape listed: "1 validation error detected: Value at '<list path>' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: <pattern>]" (for domainPatterns the list additionally ends with ", Member must not be null]"). Fixed text is the sentence and the bracketed constraint list; the member path comes from the request.
Emulator: ValidationException at the ELEMENT path with one constraint, e.g. "Value at 'records.1.member.metadata.labels.member.stringListValue.1.member' failed to satisfy constraint: Member must have length less than or equal to 64" and "Value at 'proxyConfiguration.bypass.domainPatterns.1.member' failed to satisfy constraint: Member must have length less than or equal to 253".
Why: a client parsing the member path to point a user at the offending field gets a path AWS never emits, and never learns the other constraints the value must satisfy.
Fix: the shared constraint-violation message renderer used by request validation — aggregate element constraints onto the list member path.
Traces: bedrock-agentcore.batch-create-memory-records-string-list-member-over-64-chars-rejected, bedrock-agentcore.batch-update-memory-records-string-list-member-over-64-chars-rejected, bedrock-agentcore.memory-record-metadata-list-member-over-64-chars-refused, bedrock-agentcore.browser-proxy-bypass-pattern-at-253-chars-starts-session-254-refused, bedrock-agentcore.browser-proxy-domain-pattern-over-253-characters-rejected.

Cause 2 of 9: BatchCreateMemoryRecords accepts a recordExpirySpecification below the modelled floor.
AWS: Smithy — RecordExpirySpecification.recordExpiryDurationDays is @range(min 31) ("The minimum is 31 days"), so 30 draws ValidationException (400) and no record is written.
Emulator: HTTP 201 with successfulRecords carrying status SUCCEEDED.
Why: a client's too-short TTL is silently honoured; records expire on a schedule AWS would have refused to configure.
Fix: BatchCreateMemoryRecords input validation.
Traces: bedrock-agentcore.batch-record-expiry-of-thirty-days-rejected.

Cause 3 of 9: CreateEvent enforces none of its payload size/length caps.
AWS: Smithy — CreateEvent payload is @length(max 100) and returns ValidationException (400); the recorded service additionally refuses a request body past 10 MiB, a conversational text entry past its character bound (100000 characters, applied per entry) and a json payload entry at or past 102400 bytes. No event is created in any of those cases.
Emulator: every one of them is accepted with HTTP 201 and a stored event (eventId returned).
Why: a client can write events AWS rejects; memory state diverges immediately and the same code against real AWS fails at the first oversize turn.
Fix: CreateEvent's request-size and payload-entry validation.
Traces: bedrock-agentcore.create-event-over-ten-megabytes-rejected, bedrock-agentcore.create-event-past-ten-megabytes-rejected, bedrock-agentcore.create-event-json-payload-over-102400-bytes-rejected, bedrock-agentcore.create-event-message-text-over-length-bound-rejected, bedrock-agentcore.create-event-message-text-over-limit-rejected, bedrock-agentcore.create-event-text-over-100000-characters-rejected, bedrock-agentcore.create-event-text-limit-applies-per-entry-in-characters.

Cause 4 of 9: a memory created by CreateMemory is still CREATING when the client reads it and does not reach ACTIVE, so event flows on it never start.
AWS: recorded behavior only — in the recordings the memory leaves CREATING for ACTIVE and the dependent CreateEvent/ListEvents steps run.
Emulator: the checks observe status CREATING with their wait budget exhausted ("memory never left CREATING", "memory still CREATING"), so no event assertion is reached.
Why: every client that polls GetMemory for ACTIVE before writing events blocks.
Fix: the CreateMemory state transition to ACTIVE (memory status progression in state).
Traces: bedrock-agentcore.create-event-branch-from-unknown-root-event-rejected, bedrock-agentcore.create-event-message-count-over-limit-rejected, bedrock-agentcore.list-events-branch-filter-scopes-events-to-the-named-branch.

Cause 5 of 9: IngestData enforces none of its payload size caps.
AWS: Smithy — IngestData answers 202 on success and ValidationException (400) on refusal; the recorded service refuses a payload item of 100 KiB, a json payload at or past 102400 bytes (including exactly 102400), and a combined payload past the per-request limit, ingesting nothing.
Emulator: all are accepted with HTTP 202 and a sessionId.
Why: oversize ingests that AWS refuses are absorbed, so a client's error handling is never exercised and the memory holds content AWS would not.
Fix: IngestData's payload-size validation.
Traces: bedrock-agentcore.ingest-data-payload-item-of-100-kib-rejected, bedrock-agentcore.ingest-data-json-payload-at-or-over-102400-bytes-rejected, bedrock-agentcore.ingest-data-refuses-payload-of-exactly-102400-bytes, bedrock-agentcore.ingest-data-combined-payload-over-limit-rejected, bedrock-agentcore.ingest-data-combined-payload-reaching-100-kib-rejected.

Cause 6 of 9: IngestData is accepted on a memory that has no (long-term) strategy.
AWS: recorded behavior only — IngestData writes long-term memory records, so a memory with no strategy (or no long-term strategy) is refused with ValidationException (400) until a strategy is added, after which the same call is accepted.
Emulator: accepted with HTTP 202 both before and after the strategy exists.
Why: a client believes data was ingested into long-term memory that has no extraction configured; nothing is ever extractable, and the differential the API is built around disappears.
Fix: IngestData's memory-strategy precondition check.
Traces: bedrock-agentcore.ingest-data-into-memory-without-strategy-rejected, bedrock-agentcore.ingest-data-without-long-term-strategy-rejected, bedrock-agentcore.ingest-data-rejected-until-memory-gains-a-strategy.

Cause 7 of 9: IngestData creates a short-term session/event.
AWS: recorded behavior only — IngestData feeds long-term extraction only; the ingested actor/session does not appear in ListSessions and no short-term event is written.
Emulator: ListSessions lists the ingested session beside the logged one.
Why: a client enumerating conversation sessions sees a phantom session that real AWS does not report.
Fix: the IngestData handler's write path (it must not persist a short-term session/event).
Traces: bedrock-agentcore.ingest-data-leaves-no-short-term-event-or-session.

Cause 8 of 9: ListMemoryRecords accepts a filter on an unindexed metadata key and answers matching records.
AWS: recorded behavior only — filtering on a metadata key that is not indexed is refused with ValidationException (400); only an indexed key selects.
Emulator: HTTP 200 with memoryRecordSummaries for the unindexed key (2 records returned).
Why: a client's filter appears to work in the emulator and is refused in production; worse, it reads records a real filter would not have selected.
Fix: ListMemoryRecords' filter validation against the memory's indexed keys.
Traces: bedrock-agentcore.list-memory-records-unindexed-key-filter-rejected, bedrock-agentcore.list-memory-records-filter-on-unindexed-key-refused-indexed-key-selects.

Cause 9 of 9: semantic-strategy extraction stores a placeholder transcript instead of an extracted fact.
AWS: recorded behavior only — a semantic strategy extracts the conversation's fact into the actor's own namespace as a record stating the fact (the recorded record carries the user's statement, not the assistant's turns).
Emulator: the record's text is the emulator's own sentence "no language model runs in this emulator. this long-term memory record carries the N message(s) its extraction read rather than a model's reading of them." followed by the whole transcript, so the record carries assistant-only words.
Why: a client reading long-term memory gets emulator prose and the raw transcript where AWS gives an extracted fact; any downstream retrieval or assertion on record content is wrong.
Fix: the semantic-strategy extraction that materializes long-term memory records.
Traces: bedrock-agentcore.semantic-strategy-extracts-conversation-fact-into-its-own-actor-namespace.

## Evidence
Cause 1 — got "1 validation error detected: Value at 'records.1.member.metadata.labels.member.stringListValue.1.member' failed to satisfy constraint: Member must have length less than or equal to 64"; expected "1 validation error detected: Value at 'records.1.member.metadata.labels.member.stringListValue' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [a-zA-Z0-9\\s._:/=+@-]*]". Same shape for proxyConfiguration.bypass.domainPatterns (expected list path, got '.1.member', and expected the 253/1/pattern/not-null constraint list).
Cause 2 — "the batch was expected to be refused, AWS answered {'HTTPStatusCode': 201, 'successfulRecords': [{'status': 'SUCCEEDED', ...}], 'failedRecords': []}".
Cause 3 — "CreateEvent stored an event past 10 MiB"; "expected the oversized event to be refused, but CreateEvent accepted it"; "the request was accepted, but a refusal was expected: {'HTTPStatusCode': 201, 'event': {...}}" (102400-byte json payload and 100000+-character conversational text).
Cause 4 — "memory never left CREATING" / "memory still CREATING".
Cause 5 — "expected a refusal, the call succeeded: {'HTTPStatusCode': 202, 'sessionId': ...}" for each oversize ingest.
Cause 6 — "expected a refusal, got a success: {'HTTPStatusCode': 202, 'sessionId': 'session-0000000000000001'}" on a strategy-less memory.
Cause 7 — "ListSessions lists the IngestData session: ['ingested-session', 'logged-session']".
Cause 8 — "filtering on an unindexed key returned 2 records"; "the call should have been refused; it returned {'HTTPStatusCode': 200, 'memoryRecordSummaries': [...]}".
Cause 9 — record text begins "no language model runs in this emulator. this long-term memory record carries the 4 message(s) its extraction read ...".

## Steps to Reproduce
1. BatchCreateMemoryRecords with a 65-character metadata stringListValue member and compare the ValidationException message/path (cause 1); same with a 254-character proxyConfiguration domain pattern on StartBrowserSession.
2. BatchCreateMemoryRecords with recordExpirySpecification.recordExpiryDurationDays=30 (cause 2).
3. CreateEvent with a >10 MiB body, a 100000+-character conversational text and a >=102400-byte json payload (cause 3).
4. CreateMemory then poll GetMemory for ACTIVE (cause 4).
5. IngestData with a 100 KiB payload item / exactly 102400 bytes (cause 5), on a memory with no long-term strategy (cause 6), then ListSessions (cause 7).
6. ListMemoryRecords with a filter on a non-indexed metadata key (cause 8).
7. Create a memory with a semantic strategy, write a 4-message conversation, and read the extracted record (cause 9).
