Issue-Source: trace-sweep-divergence
Issue-Trace: athena-workgroup-creation-time-epoch-seconds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: athena-workgroup-creation-time-epoch-seconds athena-spark-connect-session-endpoint-and-status-lifecycle athena-spark-notebook-create-export-and-delete
Issue-Shape-Id: com.amazonaws.athena#AmazonAthena
Issue-Key: athena|GetWorkGroup|2xx->2xx|$.WorkGroup.Configuration.EnforceWorkGroupConfiguration
Issue-Key: athena|ListWorkGroups|2xx->2xx|$.WorkGroups[Name="sim2real-probe-athena-wgts-542e1def"].UpgradeAgentConfiguration
Issue-Key: athena|GetSessionEndpoint|2xx->2xx|$.EndpointUrl
Issue-Key: athena|ExportNotebook|2xx->2xx|$.Payload
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# athena: workgroup configuration and endpoint/notebook payload serialization diverge from the recorded responses

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkGroup

## Description
FOUR causes sharing one fault class: the emulator serializes a stored resource with its own defaults and its own encoding instead of the shape AWS returns, on four read paths that passed their status checks.

Cause 1 of 4: GetWorkGroup reports Configuration.EnforceWorkGroupConfiguration false where AWS reports true.
AWS: Smithy: GetWorkGroup (GET /workgroups/{WorkGroup}, 200) returns WorkGroup, whose Configuration is a WorkGroupConfiguration. EnforceWorkGroupConfiguration (BoxedBoolean) is documented: 'If set to "true", the settings for the workgroup override client-side settings. If set to "false", client-side settings are used.' The recording shows the value AWS reports back for the workgroup as created in this fixture: true.
Emulator: returns 200 with Configuration.EnforceWorkGroupConfiguration false, i.e. it does not round-trip or default this flag the way AWS does for this workgroup configuration.
Why: this flag decides whether the workgroup's result configuration overrides the client's. A client that reads back false believes its own OutputLocation/encryption settings will be honoured when on AWS they are overridden by the workgroup - so result placement and encryption are decided differently than the client expects, and any configuration-drift check comparing the read-back flag reports a false difference.
Fix: the CreateWorkGroup/UpdateWorkGroup configuration store and the GetWorkGroup response projection in the athena service crate - persist and report EnforceWorkGroupConfiguration faithfully, including the value AWS reports when the member is not supplied.
Traces: athena-workgroup-creation-time-epoch-seconds#task#3.

Cause 2 of 4: ListWorkGroups omits each summary's UpgradeAgentConfiguration.
AWS: the on-disk Smithy model has no UpgradeAgentConfiguration shape, so this is recorded behavior only: the recorded ListWorkGroups (GET /workgroups, 200) response carries, on the summary for the workgroup under test, UpgradeAgentConfiguration = {'Status': 'OFF'} - a sub-structure with a Status member whose value for a workgroup created without it is the fixed token 'OFF'.
Emulator: returns 200 with that member absent from the workgroup's summary.
Why: a client reading the listing to inventory upgrade-agent state per workgroup sees a missing structure instead of the explicit 'OFF', and cannot distinguish 'not enabled' from 'not reported'.
Fix: the ListWorkGroups summary projection in the athena service crate - emit the upgrade-agent configuration with its default Status for every workgroup.
Traces: athena-workgroup-creation-time-epoch-seconds#task#4.

Cause 3 of 4: GetSessionEndpoint returns a SigV4-presigned URL with the auth token embedded, instead of a bare session endpoint URL.
AWS: Smithy: GetSessionEndpoint (GET /sessions/{SessionId}/endpoint, 200) returns three required members: EndpointUrl (String), AuthToken (String) and AuthTokenExpirationTime (Timestamp). The recording shows EndpointUrl as a plain https URL for the session's endpoint host with NO path beyond '/' and NO query string at all - the credential material travels in the separate AuthToken member, which is exactly why the response models it separately.
Emulator: returns 200 with EndpointUrl carrying a path and a query string: an embedded authToken parameter plus X-Amz-Algorithm, X-Amz-Credential, X-Amz-Date, X-Amz-Expires, X-Amz-SignedHeaders and X-Amz-Signature - a presigned URL. (The host and port in the emulator's URL necessarily name the emulator rather than an AWS endpoint; that part is environment-specific and is NOT the defect. The defect is the query string and embedded token on a member AWS returns unsigned and unparameterised.)
Why: a client that appends its own query parameters to EndpointUrl, or that constructs a Spark-Connect target from host+scheme and supplies AuthToken through the channel's own auth mechanism, builds a malformed target; a client that logs or stores EndpointUrl now persists credential material AWS deliberately keeps in a separate member with an explicit expiry.
Fix: the GetSessionEndpoint handler's response construction in the athena service crate - return EndpointUrl as a bare scheme://host[:port]/ URL for the session and leave the token in AuthToken with AuthTokenExpirationTime, rather than presigning the URL.
Traces: athena-spark-connect-session-endpoint-and-status-lifecycle#task#6.

Cause 4 of 4: ExportNotebook returns a re-formatted payload with a different nbformat_minor for a freshly created notebook.
AWS: Smithy: ExportNotebook (GET /notebooks/{NotebookId}/export, 200) returns NotebookMetadata and Payload (@length 1..10485760). Recorded behavior for a notebook created by CreateNotebook (i.e. whose content the service itself seeded): the payload is the compact, separator-free JSON document {"cells":[],"metadata":{},"nbformat":4,"nbformat_minor":1} - no newlines or indentation, and nbformat_minor 1.
Emulator: returns 200 with a pretty-printed payload (newlines and one-space indentation) and nbformat_minor 5.
Why: the payload is an exact byte string a client round-trips - ExportNotebook then ImportNotebook, a checksum, or a diff against a stored copy. A different nbformat_minor changes the declared notebook schema version a client's notebook library validates against, and the re-indentation makes every byte-level comparison or digest of an unmodified notebook fail.
Fix: the notebook seeding in the CreateNotebook handler and the ExportNotebook payload serializer in the athena service crate - seed and emit the notebook document in the compact form with nbformat_minor as the service records it, without re-serializing through a pretty printer.
Traces: athena-spark-notebook-create-export-and-delete#task#7.

## Evidence
Cause 1 - athena-workgroup-creation-time-epoch-seconds#task#3, GetWorkGroup, 200 vs 200: $.WorkGroup.Configuration.EnforceWorkGroupConfiguration expected True, got False.
Cause 2 - athena-workgroup-creation-time-epoch-seconds#task#4, ListWorkGroups, 200 vs 200: $.WorkGroups[Name="<workgroup-name>"].UpgradeAgentConfiguration missing (expected {'Status': 'OFF'}, got None).
Cause 3 - athena-spark-connect-session-endpoint-and-status-lifecycle#task#6, GetSessionEndpoint, 200 vs 200: $.EndpointUrl flagged signing_differs - expected a bare 'https://<sessionId>.sessions.athena.<region>.amazonaws.com' style URL with no path beyond '/' and no query string; got 'https://<host>:<port>/sessions/<sessionId>/connect/?authToken=<token>&X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=...&X-Amz-Date=...&X-Amz-Expires=600&X-Amz-SignedHeaders=host&X-Amz-Signature=...'. The host/port and the token/signature values are per-environment and per-run; the divergence is the presence of a path and of the embedded auth/SigV4 query parameters.
Cause 4 - athena-spark-notebook-create-export-and-delete#task#7, ExportNotebook, 200 vs 200: $.Payload expected '{"cells":[],"metadata":{},"nbformat":4,"nbformat_minor":1}'; got '{\n "cells": [],\n "metadata": {},\n "nbformat": 4,\n "nbformat_minor": 5\n}' - pretty-printed and nbformat_minor 5.

## Steps to Reproduce
1. athena:CreateWorkGroup for a Spark-enabled workgroup as the athena-workgroup-creation-time-epoch-seconds fixture does, then athena:GetWorkGroup on it - observe Configuration.EnforceWorkGroupConfiguration false where AWS reports true (cause 1).
2. athena:ListWorkGroups - observe that workgroup's summary has no UpgradeAgentConfiguration where AWS returns {'Status': 'OFF'} (cause 2).
3. athena:StartSession in a Spark workgroup, wait for IDLE, then athena:GetSessionEndpoint - observe EndpointUrl carries a '/sessions/<id>/connect/' path plus authToken and X-Amz-* query parameters instead of being a bare host URL with the token only in AuthToken (cause 3).
4. athena:CreateNotebook with Type IPYNB and no payload, then athena:ExportNotebook on the returned NotebookId - observe the Payload is pretty-printed JSON with nbformat_minor 5 instead of the compact document with nbformat_minor 1 (cause 4).
