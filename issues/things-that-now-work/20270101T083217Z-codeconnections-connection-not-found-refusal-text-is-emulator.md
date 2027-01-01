Issue-Source: trace-sweep-divergence
Issue-Trace: codeconnections-connection-errors
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeconnections-connection-errors codeconnections-connection-lifecycle codeconnections-host-delete-blocked-by-connection codeconnections-list-tags-for-resource-not-found
Issue-Shape-Id: com.amazonaws.codeconnections#CodeConnections_20231201
Issue-Key: codeconnections|GetConnection|4xx->4xx|$.Message
Issue-Key: codeconnections|DeleteConnection|4xx->4xx|$.Message
Issue-Key: codeconnections|ListTagsForResource|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.codeconnections#CodeConnections_20231201
Issue-Trace-Services: com.amazonaws.codeconnections#CodeConnections_20231201
Issue-Commit: e46b4ef30872c36275463e228bee3965f9ec6535

# codeconnections connection-not-found refusal text is emulator-authored, not the recorded sentence

> _Note: this issue was identified against the code base at commit `e46b4ef30872c36275463e228bee3965f9ec6535`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConnection

## Description
SHARED FAULT (3 causes): every CodeConnections operation that addresses a CONNECTION by ARN refuses an ARN that resolves to no connection with a sentence the emulator wrote itself instead of the fixed text the service answers. All three causes come out of ONE template, `connection_not_found_message` in the service's state module (src/state.rs, the `format!("Connection with ARN {connection_arn} was not found")` helper), which every connection-ARN reader and the ARN-addressed tagging surface call. The HTTP status (400) and the error code (ResourceNotFoundException) are already right on all three paths; only the `Message` diverges. Note the recorded sentence carries NO substitution at all: the service states the absence in fixed words and does NOT echo the ARN back, whereas the emulator interpolates the requested ARN. The all-zeros connection ARN in the recordings is a fixture-supplied request value, not part of the requirement.

This is a different defect from the already-open issue "codeconnections refusal messages are emulator-authored instead of the service's fixed text" (20261029T175842Z-codeconnections-refusal-messages-are-emulator-authored-instead-of.md), which covers the DeleteHost / CreateRepositoryLink / GetRepositoryLink / GetRepositorySyncStatus / UpdateSyncBlocker templates and does not carry a replay key for any connection-ARN path; the connection-not-found template below is untouched by it.

Cause 1 of 3 — GetConnection for a connection ARN this account holds no connection for (fixture codeconnections-connection-errors, step task#1).
AWS: HTTP 400 on the wire, body __type ResourceNotFoundException, Message exactly "No connection exists with the ARN" — the whole message is fixed text; there are no variable parts, the requested ConnectionArn is not echoed. (Smithy: GetConnection errors = ResourceNotFoundException @httpError 404, ResourceUnavailableException @httpError 400; GetConnection$ConnectionArn is required with pattern ^arn:aws(-[\w]+)*:(codestar-connections|codeconnections):...:connection\/[\w\-]+$. The message text itself is recorded behavior only.)
Emulator: HTTP 400, ResourceNotFoundException, Message "Connection with ARN <connectionArn> was not found" — a different sentence that additionally interpolates the ARN from the request.
Why: a client or test that matches the service's refusal sentence does not recognize the emulator's prose, and one that treats the message as fixed text sees a value spliced into it that the service never puts there.
Fix: the shared connection-not-found message template in the service's state module, stated as the service's one fixed sentence (no ARN substitution) beside the other refusal constants; the GetConnection handler needs no change beyond calling it.
Traces: codeconnections-connection-errors#task#1 (also codeconnections-connection-lifecycle#task#9, same cluster).

Cause 2 of 3 — DeleteConnection for a connection ARN that resolves to nothing, including one already deleted (fixture codeconnections-connection-errors, step task#2).
AWS: HTTP 400 on the wire, body __type ResourceNotFoundException, Message exactly "No connection exists with the ARN" — identical fixed text to cause 1, so "never minted" and "already deleted" are worded the same way. (Smithy: DeleteConnection errors = ResourceNotFoundException @httpError 404; message text recorded behavior only.)
Emulator: HTTP 400 with "Connection with ARN <connectionArn> was not found".
Why: delete-idempotency handling keys on the refusal sentence; a re-worded message makes a client's "already gone" branch miss, and teardown scripts that swallow the service's exact sentence surface the refusal as an unexpected error instead.
Fix: same shared connection-not-found template, reached from the DeleteConnection handler's lookup path.
Traces: codeconnections-connection-errors#task#2 (also codeconnections-host-delete-blocked-by-connection#teardown#7, same cluster).

Cause 3 of 3 — ListTagsForResource for a connection ARN that resolves to no connection (fixture codeconnections-list-tags-for-resource-not-found, step task#1).
AWS: HTTP 400 on the wire, body __type ResourceNotFoundException, Message exactly "No connection exists with the ARN" — the ARN-addressed tagging surface refuses a connection ARN with the connection readers' fixed sentence. (Smithy: ListTagsForResource errors = ResourceNotFoundException @httpError 404; ResourceArn is required, pattern ^arn:aws(-[\w]+)*:.+:.+:[0-9]{12}:.+$. Message text recorded behavior only.)
Emulator: HTTP 400 with "Connection with ARN <resourceArn> was not found" — the tagging surface dispatches a connection-kind ARN to the same wrong template (src/state.rs `tagging_resource_not_found_message` -> `connection_not_found_message`).
Why: tagging callers that enumerate resources and tolerate the service's exact not-found sentence fail to classify the refusal, so a missing connection looks like an unknown tagging error.
Fix: fixing the shared template fixes this path too — the tagging surface's kind dispatch is correct, the connection branch's sentence is not.
Traces: codeconnections-list-tags-for-resource-not-found#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (69 steps, 6 mismatched):
- GetConnection (codeconnections-connection-errors#task#1), expected status 400 / actual 400: $.Message value_mismatch — expected 'No connection exists with the ARN', got 'Connection with ARN arn:aws:codeconnections:<region>:<account>:connection/<uuid> was not found'. Cluster also covers codeconnections-connection-lifecycle#task#9 (GetConnection after DeleteConnection).
- DeleteConnection (codeconnections-connection-errors#task#2), expected 400 / actual 400: $.Message expected 'No connection exists with the ARN', got 'Connection with ARN arn:aws:codeconnections:<region>:<account>:connection/<uuid> was not found'. Cluster also covers codeconnections-host-delete-blocked-by-connection#teardown#7.
- ListTagsForResource (codeconnections-list-tags-for-resource-not-found#task#1), expected 400 / actual 400: $.Message expected 'No connection exists with the ARN', got 'Connection with ARN arn:aws:codeconnections:<region>:<account>:connection/<uuid> was not found'.
Source of the shared template: services/service-com-amazonaws-codeconnections-codeconnections-20231201/src/state.rs lines 967-969 (`connection_not_found_message`) and lines 1115-1121 (`tagging_resource_not_found_message`, whose Connection branch calls it). Model: services/service-com-amazonaws-codeconnections-codeconnections-20231201/smithy-model/com-amazonaws-codeconnections-codeconnections-20231201.json — GetConnection/DeleteConnection/ListTagsForResource each declare ResourceNotFoundException (@httpError 404; the wire recording shows 400, which the emulator already matches on these three paths).
The connection ARN, region and account id in the recorded requests are fixture-supplied values and are not part of the requirement; the expected message contains no substitution.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. codeconnections-connection-errors step task#1: call GetConnection with a well-formed connection ARN that was never minted; compare the response $.Message against 'No connection exists with the ARN'.
3. codeconnections-connection-errors step task#2: call DeleteConnection with that same unknown connection ARN; compare $.Message the same way.
4. codeconnections-list-tags-for-resource-not-found step task#1: call ListTagsForResource with that unknown connection ARN; compare $.Message the same way.
5. Re-check the same template through the other cluster members: codeconnections-connection-lifecycle step task#9 (GetConnection after the connection is deleted) and codeconnections-host-delete-blocked-by-connection step teardown#7 (DeleteConnection on an already-deleted connection).
