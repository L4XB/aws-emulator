Issue-Source: trace-sweep-divergence
Issue-Trace: sesv2-cloudwatch-event-destination-dimension-limit-on-create
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sesv2-cloudwatch-event-destination-dimension-limit-on-create
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|GetConfigurationSetEventDestinations|2xx->2xx|$.EventDestinations
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 4703fe5aac407ed10e155f892eae9526870e7b13

# sesv2 GetConfigurationSetEventDestinations states an empty EventDestinations array where AWS omits the member

> _Note: this issue was identified against the code base at commit `4703fe5aac407ed10e155f892eae9526870e7b13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfigurationSetEventDestinations

## Description
This issue carries 1 root cause.

Cause 1 of 1: GetConfigurationSetEventDestinations on a configuration set that holds no event destination answers 200 with an empty EventDestinations array, where AWS answers 200 with no EventDestinations member at all (fixture sesv2-cloudwatch-event-destination-dimension-limit-on-create, step task#3).

AWS: Smithy (services/service-com-amazonaws-sesv2-simpleemailservice-v2/smithy-model/com-amazonaws-sesv2-simpleemailservice-v2.json) declares GetConfigurationSetEventDestinations as GET /v2/email/configuration-sets/{ConfigurationSetName}/event-destinations, success 200, input ConfigurationSetName (@httpLabel, @required), output GetConfigurationSetEventDestinationsResponse with the single member EventDestinations targeting the EventDestinations list ('An array that includes all of the events destinations that have been configured for the configuration set'); modeled errors BadRequestException (400), NotFoundException (404), TooManyRequestsException (429). The member is not @required and the model declares no default, so the model alone does not settle presence of an EMPTY list — recorded behavior only: the recorded 200 body for a configuration set with zero attached event destinations carries NO EventDestinations key. AWS omits the member rather than serializing []. No status, error code or error message diverges here: both sides answer 200 and the divergence is purely the member set of a successful body.

Emulator: the same GET answers 200 with "EventDestinations": [] present in the body. The handler unconditionally wraps the collected destinations in Some(...), so a set with no destinations yields an explicitly stated empty array.

Why: a client cannot distinguish 'AWS stated no destinations member' from 'AWS stated an empty list', and SDK/CLI consumers that branch on member presence (botocore's 'EventDestinations' in response, Rust/Java Optional-vs-empty checks, jq 'has("EventDestinations")') take the wrong arm against the emulator. Reconcilers that treat a present-but-empty array as 'the set has been read and definitively has zero destinations' versus an absent member as 'unknown / not yet populated' make the opposite decision on the emulator from the one they make on AWS, and golden-body comparisons of the serialized response fail on a key AWS never emits.

Fix: the response projection in the GetConfigurationSetEventDestinations handler, services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/ops/get_configuration_set_event_destinations.rs — the Ok(...) arm that sets event_destinations: Some(set.event_destinations.values().map(EventDestinationRecord::view).collect()). The member must be stated only when the configuration set actually holds at least one event destination, and left absent (None) when the collection is empty, so that a set with destinations still reports them all and a set with none reports no member. The in-file comment at lines 178-181 asserts the opposite rule and is the defect; the recording contradicts it.

Traces: sesv2-cloudwatch-event-destination-dimension-limit-on-create#task#3.

Note on prior filings: the open issue 20261227T013552Z-sesv2-successful-read-response-members-diverge-getconfigurationset-omits.md covers the same family of defect (successful-read member sets diverging) for GetConfigurationSet.DeliveryOptions and ListEmailIdentityCertificates, but names neither this operation nor this replay key, so this step is not owned by it. The open issue 20261026T031713Z-cloudwatch-ses-sesv2-createconfigurationseteventdestination-is-an-unimplemented-scaffold.md concerns CreateConfigurationSetEventDestination answering 501 and is a different operation; it does not cover this read's serialization.

## Evidence
Replay of wire fixture corpus simparity-wire-aws-v1 against the emulator built from this checkout: 495 steps, 457 passed, 38 mismatched, 0 errored, 0 blocked, score 92.3%, emulator_up true (/__admin/health answered 200 and the data listener accepts). 14 divergence clusters; this is the only one carrying neither stub_path nor owned_by.

Cause 1 — fixture sesv2-cloudwatch-event-destination-dimension-limit-on-create, step task#3, GetConfigurationSetEventDestinations, expected status 200 / actual status 200:
  $.EventDestinations: type_mismatch (expected None, got [])

divergence_key: service=sesv2|GetConfigurationSetEventDestinations|status=200->200|keys=$.EventDestinations
affected_count: 1

Expected (AWS, recorded): 200, body with no EventDestinations key.
Actual (emulator): 200, body with "EventDestinations": [].

The configuration-set name in this fixture is a per-run generated value and is not part of the requirement; the requirement is that the EventDestinations member is absent from the 200 body of any configuration set holding zero event destinations, and present (listing every destination) for any set holding one or more.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay fixture sesv2-cloudwatch-event-destination-dimension-limit-on-create up to step task#3: CreateConfigurationSet with a fresh name, attempt CreateConfigurationSetEventDestination with a CloudWatch destination exceeding the dimension-configuration limit (which AWS refuses, leaving the set with zero destinations), then GET /v2/email/configuration-sets/<that name>/event-destinations.
3. Expect a 200 response whose JSON body contains NO EventDestinations key.
4. Observe a 200 response whose body is {"EventDestinations": []} — the member is stated as an empty array.
5. Control: attach one event destination to a configuration set and repeat the GET; the member must then be present and list that destination, so the fix must not drop the member unconditionally.
