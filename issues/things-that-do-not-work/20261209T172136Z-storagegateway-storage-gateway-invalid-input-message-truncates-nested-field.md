Issue-Source: trace-sweep-divergence
Issue-Trace: storagegateway-bandwidth-rate-limit-schedule-update-unknown-gateway
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: storagegateway-bandwidth-rate-limit-schedule-update-unknown-gateway storagegateway-update-maintenance-start-time-unknown-gateway-and-ranges
Issue-Shape-Id: com.amazonaws.storagegateway#StorageGateway_20130630
Issue-Key: storagegateway|UpdateBandwidthRateLimitSchedule|4xx->4xx|$.message
Issue-Key: storagegateway|UpdateMaintenanceStartTime|4xx->4xx|$.message
Issue-Commit: 0eacd9234c9fdde7e1a8056a64190935ccf138e7

# Storage Gateway invalid-input message truncates nested field paths

> _Note: this issue was identified against the code base at commit `0eacd9234c9fdde7e1a8056a64190935ccf138e7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateBandwidthRateLimitSchedule

## Description
Storage Gateway reports bad request input through InvalidGatewayRequestException with the aggregated sentence 'The following request fields contain invalid input: <field list>.' where each listed field is the FULL path to the offending member in the service's lower-camel spelling, including list indices and nested structure members. The emulator builds that sentence from the TOP-LEVEL input member only, dropping everything below it, so the caller is told which top-level parameter is involved but not which nested field is actually wrong. One defect in the shared invalid-input message builder, observed on a list-of-structures member and on a nested-structure member. 2 causes.

Cause 1 of 2: an invalid member inside a list element is reported as the list member alone (fixture storagegateway-bandwidth-rate-limit-schedule-update-unknown-gateway, step task#2).
AWS: Smithy: storagegateway#UpdateBandwidthRateLimitSchedule input is {GatewayARN (required, @length 50..500), BandwidthRateLimitIntervals (required, list, @length 0..20)}; BandwidthRateLimitInterval requires StartHourOfDay (integer @range 0..23), StartMinuteOfHour (@range 0..59), EndHourOfDay (@range 0..23), EndMinuteOfHour (@range 0..59) and DaysOfWeek (list @length 1..7). Its only client error is InvalidGatewayRequestException (httpError 400, members `message` and `error`/StorageGatewayError{errorCode,errorDetails}). The recorded response for an interval whose StartHourOfDay is out of range is HTTP 400 whose `message` is 'The following request fields contain invalid input: bandwidthRateLimitIntervals.1.member.startHourOfDay.' Fixed text: 'The following request fields contain invalid input: ' ... '.' plus the path grammar '<listMember>.<1-based index>.member.<structureMember>'. Variable parts: the lower-camel member names of the actual offending path and the index of the offending element, all taken from the request; the recorded run's '1' and 'startHourOfDay' are that request's values, not part of the template.
Emulator: answers HTTP 400 with 'The following request fields contain invalid input: bandwidthRateLimitIntervals.' - the list member name alone, with the element index and the offending structure member dropped.
Why: this message is the only machine-readable statement of WHICH field was rejected (the error carries no per-field structure), so a caller submitting a 20-element schedule is told only that something in the list is wrong and cannot locate the bad interval; retry-after-correction logic and test assertions written against AWS's path text never match.
Fix: the Storage Gateway invalid-input message builder used by UpdateBandwidthRateLimitSchedule's validation - emit the full member path (list member, 1-based element index, literal 'member', then the nested member name) rather than only the top-level input member.
Traces: storagegateway-bandwidth-rate-limit-schedule-update-unknown-gateway#task#2.

Cause 2 of 2: an invalid member inside a nested structure is reported as the structure member alone (fixture storagegateway-update-maintenance-start-time-unknown-gateway-and-ranges, step task#5).
AWS: Smithy: storagegateway#UpdateMaintenanceStartTime input is {GatewayARN (required, @length 50..500), HourOfDay @range 0..23, MinuteOfHour @range 0..59, DayOfWeek @range 0..6, DayOfMonth @range 1..28, SoftwareUpdatePreferences}; SoftwareUpdatePreferences is a structure with one member AutomaticUpdatePolicy, an enum (AutomaticUpdatePolicy: ALL_VERSIONS | EMERGENCY_VERSIONS_ONLY). Its only client error is InvalidGatewayRequestException (httpError 400). The recorded response for an unacceptable AutomaticUpdatePolicy value is HTTP 400 whose `message` is 'The following request fields contain invalid input: softwareUpdatePreferences.automaticUpdatePolicy.' Fixed text is the same sentence frame; the variable part is the dotted path of lower-camel member names from the request.
Emulator: answers HTTP 400 with 'The following request fields contain invalid input: softwareUpdatePreferences.' - the parent structure member only.
Why: same consequence - the client cannot tell which field of the nested preferences structure was rejected, and the message text diverges from AWS's.
Fix: same component - the message builder must render the dotted path through nested structure members, not stop at the top-level input member.
Traces: storagegateway-update-maintenance-start-time-unknown-gateway-and-ranges#task#5.

Related but NOT covering these: open issue 20261110T034016Z-storagegateway-storage-gateway-error-replies-use-non-aws-exception.md (cause 1) reports CreateTapePool emitting the generic '1 validation error detected: ...' wording instead of this sentence; it is about the sentence FRAME for flat top-level members and carries only the CreateTapePool fixture as its replay key. Replay reports these two clusters as unowned: here the frame is already right and the FIELD PATH inside it is truncated, so they must be closed separately.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true). Both clusters service=storagegateway, verdict=mismatch, expected 400 / actual 400, differing key $.message.

Cause 1 - UpdateBandwidthRateLimitSchedule, divergence_key service=storagegateway|UpdateBandwidthRateLimitSchedule|status=400->400|keys=$.message:
  $.message: expected 'The following request fields contain invalid input: bandwidthRateLimitIntervals.1.member.startHourOfDay.'
               actual 'The following request fields contain invalid input: bandwidthRateLimitIntervals.'
  cluster member: storagegateway-bandwidth-rate-limit-schedule-update-unknown-gateway#task#2

Cause 2 - UpdateMaintenanceStartTime, divergence_key service=storagegateway|UpdateMaintenanceStartTime|status=400->400|keys=$.message:
  $.message: expected 'The following request fields contain invalid input: softwareUpdatePreferences.automaticUpdatePolicy.'
               actual 'The following request fields contain invalid input: softwareUpdatePreferences.'
  cluster member: storagegateway-update-maintenance-start-time-unknown-gateway-and-ranges#task#5

In both cases the HTTP status (400) and the sentence frame match; only the field path inside the message is truncated to its first path segment.

Model basis: services/service-com-amazonaws-storagegateway-storagegateway-20130630/smithy-model - UpdateBandwidthRateLimitSchedule input {GatewayARN required, BandwidthRateLimitIntervals required list @length 0..20}, BandwidthRateLimitInterval{StartHourOfDay/StartMinuteOfHour/EndHourOfDay/EndMinuteOfHour/DaysOfWeek all required, integer @range 0..23 / 0..59}; UpdateMaintenanceStartTime input {GatewayARN required, HourOfDay @range 0..23, MinuteOfHour @range 0..59, DayOfWeek @range 0..6, DayOfMonth @range 1..28, SoftwareUpdatePreferences{AutomaticUpdatePolicy enum}}; client error set for both is exactly [InvalidGatewayRequestException httpError 400].

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: POST to the Storage Gateway endpoint with X-Amz-Target StorageGateway_20130630.UpdateBandwidthRateLimitSchedule and a BandwidthRateLimitIntervals list whose second element has a StartHourOfDay outside 0..23 (fixture storagegateway-bandwidth-rate-limit-schedule-update-unknown-gateway, step task#2). Observe the message naming only 'bandwidthRateLimitIntervals' instead of 'bandwidthRateLimitIntervals.1.member.startHourOfDay'.
3. Cause 2: POST with X-Amz-Target StorageGateway_20130630.UpdateMaintenanceStartTime and a SoftwareUpdatePreferences whose AutomaticUpdatePolicy is not an accepted value (fixture storagegateway-update-maintenance-start-time-unknown-gateway-and-ranges, step task#5). Observe the message naming only 'softwareUpdatePreferences' instead of 'softwareUpdatePreferences.automaticUpdatePolicy'.
