Issue-Source: trace-sweep-divergence
Issue-Trace: appconfigdata-idempotent-token-reuse
Issue-Step: task#9
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: appconfigdata-idempotent-token-reuse appconfigdata-lacs-traj-configuration-token-reuse-is-not-refused
Issue-Shape-Id: com.amazonaws.appconfigdata#AppConfigData
Issue-Key: appconfigdata|GetLatestConfiguration|2xx->4xx|$.marker
Issue-Key: appconfigdata|GetLatestConfiguration|2xx->4xx|$.reused
Issue-Key: appconfigdata|GetLatestConfiguration|2xx->4xx|$headers.next-poll-configuration-token
Issue-Key: appconfigdata|GetLatestConfiguration|2xx->4xx|$headers.next-poll-interval-in-seconds
Issue-Key: appconfigdata|GetLatestConfiguration|2xx->4xx|status
Issue-Key: appconfigdata|GetLatestConfiguration|2xx->4xx|$.useNewBackend
Issue-Key: appconfigdata|GetLatestConfiguration|2xx->4xx|$headers.version-label
Issue-Key: appconfigdata|GetLatestConfiguration|2xx->4xx|$
Issue-Key: appconfigdata|GetLatestConfiguration|2xx->4xx|$headers.content-length
Issue-Finder-Service: com.amazonaws.appconfigdata#AppConfigData
Issue-Trace-Services: com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: 34df3c1113cc19155b95b8e8efa87f2b2b98b219

# GetLatestConfiguration refuses a re-presented ConfigurationToken with 400 BadRequestException "Token expired" instead of serving the configuration again

> _Note: this issue was identified against the code base at commit `34df3c1113cc19155b95b8e8efa87f2b2b98b219`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLatestConfiguration

## Description
Three wire-fixture divergence clusters, all on appconfigdata GetLatestConfiguration, share one root cause: the handler treats a ConfigurationToken as single-use. Every poll that reaches the rotation step calls `state.spend_token(&token, rotation_at)`, after which the store's own verdict function answers that token `TokenLookup::Expired`, so ANY later presentation of a token the service itself minted is refused HTTP 400 BadRequestException instead of being served. Each cluster below is a separate recorded poll sequence that must be replayed green before this is closed.

Cause 1 of 4 (fixture appconfigdata-idempotent-token-reuse, step task#9): a session token is polled, then the SAME token is presented again. AWS: Smithy — GetLatestConfiguration is `@readonly`, GET /configuration, success 200; input GetLatestConfigurationRequest$ConfigurationToken targets `Token` (@required, @httpQuery(configuration_token), @pattern ^\S{1,8192}$); output members NextPollConfigurationToken (@httpHeader Next-Poll-Configuration-Token), NextPollIntervalInSeconds (@httpHeader Next-Poll-Interval-In-Seconds), ContentType (@httpHeader Content-Type), VersionLabel (@httpHeader Version-Label) and Configuration (@httpPayload); the modelled refusals are BadRequestException(400), ResourceNotFoundException(404), ThrottlingException(429), InternalServerException(500). The model's prose for the operation advises that the successor token "should always replace the token used for the just-completed call", but recorded behavior only: the real service still resolves a previously-presented token for the session's lifetime and answers it 200 with the configuration payload, a Next-Poll-Interval-In-Seconds header and a FRESHLY minted Next-Poll-Configuration-Token. The recording's expected answer carries the deployed JSON body (its `reused` and `marker` members come from the configuration the fixture deployed, not from any fixed text) and Next-Poll-Interval-In-Seconds equal to the interval negotiated for that session. Emulator: 400, with no body members and none of the poll headers present (replay reports `status: expected 200, got 400`; `$.reused`, `$.marker`, `$headers.next-poll-interval-in-seconds`, `$headers.next-poll-configuration-token` all missing).

Cause 2 of 4 (fixture appconfigdata-lacs-traj-configuration-token-reuse-is-not-refused, step task#10; the same cluster also covers steps task#14 and task#15 of that fixture): a re-presented token over a configuration deployed with a version label. AWS, recorded behavior only: 200 with the deployed payload, Next-Poll-Interval-In-Seconds, a fresh Next-Poll-Configuration-Token and the Version-Label header echoing the label of the deployed hosted version (the label value is drawn from the deployment, not fixed text). Emulator: 400; `$.useNewBackend`, `$headers.next-poll-interval-in-seconds`, `$headers.next-poll-configuration-token` and `$headers.version-label` are all absent.

Cause 3 of 4 (same fixture, steps task#14 and task#15, replayed as members of the cluster represented by task#10): the later re-presentations in the same poll chain are refused identically, so a chain that polls, re-polls and polls again never recovers. A fixer must confirm those two steps as well as task#10.

Cause 4 of 4 (fixture appconfigdata-lacs-traj-configuration-token-reuse-is-not-refused, step task#12): a re-presented token whose session has nothing new to serve. AWS, recorded behavior only: 200 with the (empty) configuration document for that poll plus Next-Poll-Interval-In-Seconds and a fresh Next-Poll-Configuration-Token. Emulator: 400 whose body is the BadRequestException envelope — `Message: "Token expired"`, `Reason: "InvalidParameters"`, `Details.InvalidParameters.ConfigurationToken.Problem: "Expired"` (Content-Length 133 for this one recording). In that message `"Token expired"` is entirely fixed text that the service pairs with the `Expired` problem and carries nothing from the request; the defect is not the wording but that this refusal class is reached at all for a token that is still within its lifetime. The request/state-derived parts of a CORRECT answer here are the configuration bytes, their Content-Type, the version label and the newly minted successor token.

Why: a client that relies on AWS's behavior breaks hard. An SDK retry of a dropped poll response, a client that persists its token across a restart, two threads or processes sharing one session token, or any agent that re-reads its last token all receive a 400 for a token that is still valid; because `Expired` is indistinguishable to the client from a genuinely dead token, the client must abandon the session and call StartConfigurationSession again, and a fan-out of N concurrent polls of one token has exactly one succeed. Under the recording, every one of those calls is served.

Fix: the GetLatestConfiguration handler's rotation step — stop spending the presented token so that a token's usability is bounded only by its own lifetime and the session's withdrawal, while still minting a successor on every served poll; the store's token-verdict function must then stop reporting a previously-served token as `Expired`, and any cap/eviction ordering keyed off "has served a poll" needs an ordering that does not imply unusability. Related open issue 20261215T195032Z-appconfigdata-getlatestconfiguration-spends-the-presented-configurationtoken-so-re-presenting describes the same spend from the BEHAVIORAL corpus; it carries no wire replay key, so these fixture steps are not covered by it and must be replayed in addition. Open issues 20261213T181533Z (withdrawal deadline) and 20261215T065853Z (which problem a refusal names) concern different faults.

Traces: appconfigdata-idempotent-token-reuse#task#9; appconfigdata-lacs-traj-configuration-token-reuse-is-not-refused#task#10, #task#12, #task#14, #task#15.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 83/88 steps passed, 5 mismatched, 0 blocked):

1) fixture appconfigdata-idempotent-token-reuse, step task#9, operation GetLatestConfiguration, verdict mismatch:
   status: expected 200, got 400
   $.reused: missing (expected True, got None)
   $.marker: missing (expected 'idempotent-token-reuse', got None)
   $headers.next-poll-interval-in-seconds: missing (expected '60', got None)
   $headers.next-poll-configuration-token: missing (expected '<shaped-not-asserted>', got None)

2) fixture appconfigdata-lacs-traj-configuration-token-reuse-is-not-refused, step task#10 (cluster also covers task#14, task#15), verdict mismatch:
   status: expected 200, got 400
   $.useNewBackend: missing (expected False, got None)
   $headers.next-poll-interval-in-seconds: missing (expected '60', got None)
   $headers.next-poll-configuration-token: missing (expected '<shaped-not-asserted>', got None)
   $headers.version-label: missing (expected a deployed version label, got None)

3) fixture appconfigdata-lacs-traj-configuration-token-reuse-is-not-refused, step task#12, verdict mismatch:
   status: expected 200, got 400
   $: value_mismatch (expected {}, got {'Details': {'InvalidParameters': {'ConfigurationToken': {'Problem': 'Expired'}}}, 'Message': 'Token expired', 'Reason': 'InvalidParameters'})
   $headers.next-poll-interval-in-seconds: missing (expected '60', got None)
   $headers.next-poll-configuration-token: missing (expected '<shaped-not-asserted>', got None)
   $headers.content-length: shape_mismatch (expected a payload length, got '133')

Emulator code that produces it — services/service-com-amazonaws-appconfigdata-appconfigdata/src/ops/get_latest_configuration.rs:591-606:
    let next_poll_configuration_token = {
        let mut state = state.lock();
        let rotation_at = std::time::SystemTime::now();
        match state.lookup_token(&token, rotation_at) {
            crate::state::TokenLookup::Usable(_) => {}
            crate::state::TokenLookup::Expired => {
                return Err(bad_configuration_token("Expired"))
            }
            ...
        }
        // The presented token has now served the one call it authorises, so it is spent:
        state.spend_token(&token, rotation_at);
and the handler's own comment at :577-578 ("two polls presenting one token cannot both be served: the first to reach this guard spends it and the other is refused"), which is the behavior the recordings contradict.

Smithy (model_path services/service-com-amazonaws-appconfigdata-appconfigdata/smithy-model/com-amazonaws-appconfigdata-appconfigdata.json), smithy_query query="operation" operation="GetLatestConfiguration": readonly: true, http GET /configuration code 200; output NextPollConfigurationToken (@httpHeader Next-Poll-Configuration-Token), NextPollIntervalInSeconds (@httpHeader Next-Poll-Interval-In-Seconds, default 0), ContentType (@httpHeader Content-Type), VersionLabel (@httpHeader Version-Label), Configuration (@httpPayload, sensitive blob); errors BadRequestException(400), ResourceNotFoundException(404), ThrottlingException(429), InternalServerException(500).

## Steps to Reproduce
1. Clone this branch and boot the emulator built from it (AppConfigData plus the AppConfig control plane over one shared engine).
2. Replay fixture appconfigdata-idempotent-token-reuse and stop at step task#9: the fixture deploys a hosted configuration, StartConfigurationSession over the (application, environment, configuration profile) triple, polls the InitialConfigurationToken once (served 200), then presents the SAME token again. Observed: HTTP 400 BadRequestException, Message "Token expired", Reason "InvalidParameters", Details.InvalidParameters.ConfigurationToken.Problem "Expired", with no Next-Poll-Interval-In-Seconds and no Next-Poll-Configuration-Token header. Expected per the recording: 200 with the deployed JSON payload, Next-Poll-Interval-In-Seconds and a freshly minted Next-Poll-Configuration-Token.
3. Replay fixture appconfigdata-lacs-traj-configuration-token-reuse-is-not-refused and watch steps task#10, task#12, task#14 and task#15 — each re-presents a token the session already minted (task#12 over a session with nothing new to serve, the others over a labelled deployment). Observed: all four answered 400 with the same BadRequestException envelope; task#12's body is the envelope where the recording expects the configuration document, and the Version-Label header is absent on task#10. Expected: 200 with the configuration payload, Content-Type, Version-Label, Next-Poll-Interval-In-Seconds and a fresh Next-Poll-Configuration-Token on every one of them.
4. Minimal repro without the fixtures: StartConfigurationSession, call GetLatestConfiguration?configuration_token=T twice. The first answers 200; the second answers 400 "Token expired".
5. After the fix, re-replay both fixtures end to end — all five steps (appconfigdata-idempotent-token-reuse#task#9 and appconfigdata-lacs-traj-configuration-token-reuse-is-not-refused#task#10, #task#12, #task#14, #task#15) must pass.
