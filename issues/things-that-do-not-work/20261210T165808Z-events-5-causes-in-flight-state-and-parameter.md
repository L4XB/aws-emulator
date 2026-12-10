Issue-Source: trace-sweep-divergence
Issue-Trace: events-create-connection-resource-configuration-arn-length-at-and-over-2048
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: events-create-connection-resource-configuration-arn-length-at-and-over-2048 events-deauthorize-connection-while-deauthorizing-is-refused events-list-replays-event-source-arn-length-at-and-over-1600 events-update-archive-while-key-change-is-updating-is-refused events-update-event-bus-dead-letter-arn-length-bound
Issue-Shape-Id: com.amazonaws.eventbridge#AWSEvents
Issue-Key: events|CreateConnection|4xx->2xx|$.__type
Issue-Key: events|CreateConnection|4xx->2xx|$.message
Issue-Key: events|CreateConnection|4xx->2xx|status
Issue-Key: events|DescribeConnection|4xx->2xx|$.__type
Issue-Key: events|DescribeConnection|4xx->2xx|$.message
Issue-Key: events|DescribeConnection|4xx->2xx|status
Issue-Key: events|DeauthorizeConnection|4xx->2xx|$.__type
Issue-Key: events|DeauthorizeConnection|4xx->2xx|$.message
Issue-Key: events|DeauthorizeConnection|4xx->2xx|status
Issue-Key: events|ListReplays|4xx->2xx|$.__type
Issue-Key: events|ListReplays|4xx->2xx|$.message
Issue-Key: events|ListReplays|4xx->2xx|status
Issue-Key: events|UpdateArchive|4xx->2xx|$.__type
Issue-Key: events|UpdateArchive|4xx->2xx|$.message
Issue-Key: events|UpdateArchive|4xx->2xx|status
Issue-Key: events|DescribeArchive|2xx->2xx|$.Description
Issue-Key: events|UpdateEventBus|2xx->4xx|$.Arn
Issue-Key: events|UpdateEventBus|2xx->4xx|$.Name
Issue-Key: events|UpdateEventBus|2xx->4xx|status
Issue-Key: events|DescribeEventBus|2xx->2xx|$.DeadLetterConfig
Issue-Finder-Service: com.amazonaws.eventbridge#AWSEvents
Issue-Trace-Services: com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 2516e17b76e5b893c245e1aec7be47710f0c3323

# events: 5 causes — in-flight-state and parameter gates missing, so connections, archives and buses accept writes AWS refuses

> _Note: this issue was identified against the code base at commit `2516e17b76e5b893c245e1aec7be47710f0c3323`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnection

## Description
Five net-new root causes in the EventBridge (events) wire surface, all of the same family: a write that real EventBridge refuses is admitted (or, in the last cause, a write it accepts is refused), and the following read then reports state AWS never holds. Numbered so each is closed on its own; all five are grounded in the replayed wire fixtures named under each cause.

Cause 1 of 5: CreateConnection accepts InvocationConnectivityParameters on a connection whose AuthorizationType is not OAUTH_CLIENT_CREDENTIALS, and the connection it then creates makes the following DescribeConnection succeed.
AWS: Smithy: CreateConnection.AuthorizationType -> ConnectionAuthorizationType enum (BASIC | OAUTH_CLIENT_CREDENTIALS | API_KEY), required; CreateConnection.InvocationConnectivityParameters -> ConnectivityResourceParameters{ResourceParameters -> ConnectivityResourceConfigurationArn{ResourceConfigurationArn required, @length 0..2048, @pattern ^(?:^arn:[a-z0-9\-]+:vpc-lattice:[a-zA-Z0-9\-]+:\d{12}:resourceconfiguration/rcfg-[0-9a-z]{17}$|^$)$}; modeled errors include ValidationException's protocol channel and ResourceNotFoundException (400). Recorded behavior: the pairing rule is enforced by the service, not by the shape — connectivity parameters are only accepted together with the OAUTH_CLIENT_CREDENTIALS authorization type, and otherwise the create is refused 400 ValidationException with the fixed text "Failed to create the connection(s). Parameter ConnectivityParameters is not valid. Reason: Parameter 'ConnectivityParameters' is only supported with 'OAUTH_CLIENT_CREDENTIALS' AuthorizationType." (that whole sentence is fixed text — it carries no value from the request). Because the create is refused, the connection does not exist, so the next DescribeConnection on that name is refused 400 ResourceNotFoundException with the fixed text "Failed to describe the connection(s). Connection '<Name>' does not exist.", whose only variable part is the connection name the request carried.
Emulator: both calls answer 200. The create returns a connection (status 400 -> 200, with $.__type and $.message absent where ValidationException/that message were expected), and the describe then returns that connection (status 400 -> 200, no ResourceNotFoundException).
Why: a client that relies on the pairing rule never sees it — the emulator stores a connection real EventBridge cannot hold (connectivity parameters attached to a BASIC/API_KEY connection), its error handling for the ValidationException is never exercised, and a later DescribeConnection reports a resource that would not exist in production, so cleanup/existence probes take the wrong branch.
Fix: the request-validation layer of the CreateConnection handler (services/service-com-amazonaws-eventbridge-awsevents/src/ops/create_connection.rs) — reject InvocationConnectivityParameters unless AuthorizationType is OAUTH_CLIENT_CREDENTIALS, with the wording above; DescribeConnection's not-found path is correct once nothing was stored.
Traces: events-create-connection-resource-configuration-arn-length-at-and-over-2048#task#3 (create) and #task#4 (the dependent describe).

Cause 2 of 5: DeauthorizeConnection on a connection that is already deauthorizing is accepted instead of refused as a concurrent modification.
AWS: Smithy: DeauthorizeConnection models ConcurrentModificationException (client, HTTP 400) — "There is concurrent modification on a rule, target, archive, or replay" — and ConnectionState includes the in-flight values AUTHORIZING/DEAUTHORIZING. Recorded behavior: while a connection sits in DEAUTHORIZING, a second DeauthorizeConnection for it is refused 400 ConcurrentModificationException with the fixed text "Failed to deauthorize the connection(s). Connection '<Name>' was modified concurrently." — the connection name is the only variable part.
Emulator: answers 200 with a DeauthorizeConnection result (status 400 -> 200; $.__type and $.message absent where ConcurrentModificationException and that message were expected), so a second deauthorization is allowed to overlap the first.
Why: a client cannot observe EventBridge's single-writer rule on a connection; retry/backoff logic keyed on ConcurrentModificationException is never triggered, and two overlapping deauthorizations are reported as both succeeding.
Fix: the DeauthorizeConnection handler's state guard (src/ops/deauthorize_connection.rs) — refuse when the stored connection's ConnectionState is an in-flight transition (DEAUTHORIZING/AUTHORIZING/UPDATING/CREATING/DELETING as the operation requires), with the ConcurrentModificationException wording above.
Traces: events-deauthorize-connection-while-deauthorizing-is-refused#task#3.

Cause 3 of 5: ListReplays accepts an EventSourceArn that is not an archive ARN and answers a listing instead of refusing it.
AWS: Smithy: ListReplays.EventSourceArn targets ArchiveArn @length 1..1600 @pattern ^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$ — the modeled pattern admits any events ARN with a '/' in its resource part, so the "must be an archive" rule is a service-side check rather than a shape constraint. Recorded behavior: an EventSourceArn that is a well-formed events ARN but does not name an archive is refused 400 ValidationException with the fixed text "Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN." (no value from the request appears in it).
Emulator: answers 200 with a replay listing (status 400 -> 200; $.__type/$.message absent where ValidationException and that message were expected).
Why: a caller that passes the wrong ARN kind (for example an event-bus ARN) silently gets an empty/ unrelated listing here and a 400 in production, so the bug surfaces only after deployment; filter-validation branches are never exercised.
Fix: the ListReplays handler's filter validation (src/ops/list_replays.rs) — classify the EventSourceArn before filtering and refuse a non-archive ARN with the wording above.
Traces: events-list-replays-event-source-arn-length-at-and-over-1600#task#4.

Cause 4 of 5: UpdateArchive on an archive that is UPDATING is applied instead of refused, so DescribeArchive then reports an update AWS never accepted.
AWS: Smithy: UpdateArchive models ConcurrentModificationException (client, HTTP 400); ArchiveState includes UPDATING; UpdateArchive.Description -> ArchiveDescription @length 0..512. Recorded behavior: while a previous update (here a KMS key change) is still in flight and the archive is UPDATING, a further UpdateArchive is refused 400 ConcurrentModificationException with the fixed text "Archive <ArchiveName> was modified concurrently." — the archive name is the only variable part, and it is NOT quoted in this message (unlike the connection messages above). Because the update is refused, nothing it carried is applied: the following DescribeArchive reports the archive WITHOUT a Description member.
Emulator: the update answers 200 (status 400 -> 200, no ConcurrentModificationException) AND applies the payload, so the following DescribeArchive returns $.Description present where AWS returns no Description at all ($.Description unexpected_present).
Why: the emulator has no single-writer rule on an archive, so a client's concurrency handling is never exercised and, worse, the state diverges permanently — a description/pattern/retention change that production would have rejected is durable here, and every later read of that archive disagrees with AWS.
Fix: the UpdateArchive handler's state guard (src/ops/update_archive.rs) — refuse the update while the stored archive's State is UPDATING (and the other in-flight states the operation owns) BEFORE mutating the record, with the ConcurrentModificationException wording above; DescribeArchive's rendering is correct once no mutation happened.
Traces: events-update-archive-while-key-change-is-updating-is-refused#task#6 (the refused update) and #task#7 (the archive read that shows the update was applied).

Cause 5 of 5: UpdateEventBus' DeadLetterConfig.Arn length gate is wrong in both directions — an ARN within the modeled bound is refused, and an ARN past the bound is stored and reported.
AWS: Smithy: UpdateEventBus.DeadLetterConfig -> DeadLetterConfig{Arn -> ResourceArn @length 1..1600}; UpdateEventBus models ConcurrentModificationException, OperationDisabledException and ResourceNotFoundException (all 400), so an over-long value is refused on the protocol ValidationException channel. Recorded behavior: a DeadLetterConfig whose Arn is within the 1600-character bound is ACCEPTED — 200 with $.Arn (the bus ARN) and $.Name (the bus name) in the response — while a DeadLetterConfig whose Arn exceeds the bound is not stored at all, so the following DescribeEventBus returns NO DeadLetterConfig member.
Emulator: the accepted case is refused — status 200 -> 400, with $.Arn and $.Name missing from the response — while the over-bound case was admitted: the following DescribeEventBus reports $.DeadLetterConfig present (an SQS queue ARN far longer than the modeled 1600-character bound) where AWS reports none. Hypothesis: the handler measures something other than the whole ResourceArn string (for example only the queue-name segment, or an inverted/shifted threshold), so its accept/refuse boundary sits on the wrong side of the modeled limit in both directions.
Why: a client that configures a bus dead-letter queue gets the opposite verdict from production in both directions — a legal configuration fails here and must be worked around, while an illegal one is accepted and then reported by DescribeEventBus, so IaC drift detection and bus-policy/DLQ audits read a value real EventBridge would never hold.
Fix: the UpdateEventBus handler's validation of DeadLetterConfig.Arn (src/ops/update_event_bus.rs) — apply the modeled @length 1..1600 to the full ARN value and refuse only past it, with the protocol ValidationException wording for a length violation; the DescribeEventBus rendering follows from what is stored.
Traces: events-update-event-bus-dead-letter-arn-length-bound#task#6 (the refused in-bound update) and #task#7 (the bus read showing the over-bound ARN stored).

Note on the bootstrap gate: get_bootstrap_status() reports NO pending services (it lists crate tokens such as `service-com-amazonaws-eventbridge-awsevents` rather than the wire's `events` token), and the corpus replayed 1592/1610 steps green against a serving emulator, so these are fidelity findings on a stood-up service.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 1610 steps, 1592 passed, 18 mismatched, score 98.9%, bootstrap_signal false. Every cause below is a divergence cluster with stub_path empty and owned_by empty (net-new, not owned by any open issue).

Cause 1 — fixture events-create-connection-resource-configuration-arn-length-at-and-over-2048:
  step task#3 (CreateConnection): status: expected 400, got 200; $.__type: missing (expected 'ValidationException'); $.message: missing (expected "Failed to create the connection(s). Parameter ConnectivityParameters is not valid. Reason: Parameter 'ConnectivityParameters' is only supported with 'OAUTH_CLIENT_CREDENTIALS' AuthorizationType.").
  step task#4 (DescribeConnection): status: expected 400, got 200; $.__type: missing (expected 'ResourceNotFoundException'); $.message: missing (expected "Failed to describe the connection(s). Connection '<name>' does not exist." — the recorded run's name was a generated probe name and is not part of the requirement).

Cause 2 — fixture events-deauthorize-connection-while-deauthorizing-is-refused, step task#3 (DeauthorizeConnection):
  status: expected 400, got 200; $.__type: missing (expected 'ConcurrentModificationException'); $.message: missing (expected "Failed to deauthorize the connection(s). Connection '<name>' was modified concurrently.").

Cause 3 — fixture events-list-replays-event-source-arn-length-at-and-over-1600, step task#4 (ListReplays):
  status: expected 400, got 200; $.__type: missing (expected 'ValidationException'); $.message: missing (expected 'Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN.').

Cause 4 — fixture events-update-archive-while-key-change-is-updating-is-refused:
  step task#6 (UpdateArchive): status: expected 400, got 200; $.__type: missing (expected 'ConcurrentModificationException'); $.message: missing (expected 'Archive <archive-name> was modified concurrently.').
  step task#7 (DescribeArchive): $.Description: unexpected_present (expected None, got the description the refused update carried).

Cause 5 — fixture events-update-event-bus-dead-letter-arn-length-bound:
  step task#6 (UpdateEventBus): status: expected 200, got 400; $.Arn: missing (expected the bus ARN); $.Name: missing (expected the bus name). The expected record carries no error document, so the replay reports only the status and the two missing output members for the emulator's refusal.
  step task#7 (DescribeEventBus): $.DeadLetterConfig: unexpected_present (expected None, got {'Arn': '<an SQS queue ARN whose length exceeds the modeled ResourceArn max of 1600>'}).

Smithy model consulted: services/service-com-amazonaws-eventbridge-awsevents/smithy-model/com-amazonaws-eventbridge-awsevents.json — CreateConnection/DescribeConnection/DeauthorizeConnection/ListReplays/UpdateArchive/DescribeArchive/UpdateEventBus signatures and errors, ConnectionAuthorizationType, ConnectivityResourceParameters, ConnectivityResourceConfigurationArn, ConnectionState, ArchiveState, DeadLetterConfig, ConcurrentModificationException (400), ResourceNotFoundException (400).

## Steps to Reproduce
Cause 1:
1. CreateConnection Name=<conn> AuthorizationType=API_KEY (or BASIC) with the matching AuthParameters, AND InvocationConnectivityParameters.ResourceParameters.ResourceConfigurationArn=<a vpc-lattice resourceconfiguration ARN> — expect 400 ValidationException "Failed to create the connection(s). Parameter ConnectivityParameters is not valid. Reason: Parameter 'ConnectivityParameters' is only supported with 'OAUTH_CLIENT_CREDENTIALS' AuthorizationType."; observe 200 and a created connection.
2. DescribeConnection Name=<conn> — expect 400 ResourceNotFoundException "Failed to describe the connection(s). Connection '<conn>' does not exist."; observe 200.

Cause 2:
1. CreateConnection Name=<conn> with an authorization type that can be authorized, and bring it to an authorized state.
2. DeauthorizeConnection Name=<conn> once, so the connection enters DEAUTHORIZING.
3. DeauthorizeConnection Name=<conn> again while it is still DEAUTHORIZING — expect 400 ConcurrentModificationException "Failed to deauthorize the connection(s). Connection '<conn>' was modified concurrently."; observe 200.

Cause 3:
1. ListReplays EventSourceArn=<a well-formed events ARN that is not an archive ARN, e.g. an event-bus ARN> — expect 400 ValidationException 'Parameter EventSourceArn is not valid. Reason: Must contain an archive ARN.'; observe 200 with a listing.

Cause 4:
1. CreateArchive ArchiveName=<arc> on a bus; wait for ENABLED.
2. UpdateArchive ArchiveName=<arc> with a KmsKeyIdentifier change so the archive enters UPDATING.
3. UpdateArchive ArchiveName=<arc> Description=<text> while it is UPDATING — expect 400 ConcurrentModificationException 'Archive <arc> was modified concurrently.'; observe 200.
4. DescribeArchive ArchiveName=<arc> — expect NO Description member; observe the description from step 3.

Cause 5:
1. CreateEventBus Name=<bus>.
2. UpdateEventBus Name=<bus> DeadLetterConfig.Arn=<an SQS queue ARN longer than 1600 characters> — expect a 400 refusal and nothing stored; observe it admitted.
3. UpdateEventBus Name=<bus> DeadLetterConfig.Arn=<an SQS queue ARN at/within the 1600-character bound> — expect 200 with Arn and Name; observe 400 with neither.
4. DescribeEventBus Name=<bus> — expect NO DeadLetterConfig member; observe the over-bound ARN from step 2.
