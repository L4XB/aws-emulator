Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds customer-profiles-list-upload-jobs-shows-a-created-job-until-its-domain-is-deleted customer-profiles-update-domain-persists-a-new-default-expiration
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*]
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].CalculatedAttributeName
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].Description
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].DisplayName
Issue-Key: customer-profiles|ListUploadJobs|4xx->4xx|$.Message
Issue-Key: customer-profiles|UpdateDomain|2xx->2xx|$.DeadLetterQueueUrl
Issue-Key: customer-profiles|GetDomain|2xx->2xx|$.DeadLetterQueueUrl
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 2013aa8dc5129bd9efcbb05fec2b949e887eab8a

# customer-profiles: 4 net-new causes — incomplete default calculated-attribute set, wrong domain-not-found message, DeadLetterQueueUrl echoed on an unserved authority

> _Note: this issue was identified against the code base at commit `2013aa8dc5129bd9efcbb05fec2b949e887eab8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> **Resolution status.** Causes 2, 3 and 4 are fixed: `ListUploadJobs` now words an absent
> domain as the service does on that path, and the `DeadLetterQueueUrl` both domain
> operations report is on an authority the emulator answers on (the shared SQS queue-URL
> builder was repaired in the meantime). Cause 1 is only PARTIALLY fixed: the catalog of
> service-provided calculated attribute definitions was extended by the six entries this
> report establishes by name, label and sentence — `_lifetime_value_high`,
> `_lifetime_value_low`, `_max_scroll_percentage`, `_max_session_duration`,
> `_maximum_hold_time` and `_most_frequent_channel` — so the listing runs through index 43
> instead of stopping at index 37, and `$.Items[44]` onward still diverge. The names and
> labels of those remaining entries are established by no observation available in this
> checkout, and the catalog
> (`services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/state/standard_calculated_attributes.rs`)
> holds an entry only where the service's own name AND label for it are known, so they are
> left out rather than invented. A further observation of
> `ListCalculatedAttributeDefinitions` on a fresh domain is what extends the table again.

## Operation
ListCalculatedAttributeDefinitions

## Description
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up true, /__admin/health 200, data listener accepting; 623 steps, 41 mismatched, score 93.4%) leaves four net-new customer-profiles divergence clusters once the one cluster already owned by an open issue is excluded. 4 causes, on three separate code paths: the seeded set of standard calculated attribute definitions, the ResourceNotFoundException message for an absent domain, and the DeadLetterQueueUrl a domain hands back.

Cause 1 of 4 — ListCalculatedAttributeDefinitions omits the tail of the Amazon Connect standard (system) calculated attribute definitions.
AWS: Smithy (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json): ListCalculatedAttributeDefinitions GET /domains/{DomainName}/calculated-attributes -> 200 {Items: CalculatedAttributeDefinitionsList, NextToken}; each item carries CalculatedAttributeName, DisplayName, Description, Status, CreatedAt, LastUpdatedAt, Tags. The model does not enumerate the standard definitions, so their content is recorded behavior only: a domain is pre-populated with the full set of Amazon Connect standard calculated attributes whose names are `_`-prefixed, each with its fixed DisplayName and Description, Status COMPLETED and empty Tags, and the page is ordered by CalculatedAttributeName (so `_`-prefixed standard names precede a customer-created lowercase name). In the recording the page holds 52 items: 51 standard definitions followed by the one the fixture created.
Emulator: answers 200 with only 39 items — the first 38 standard definitions, then the customer-created definition. Every standard definition from `_lifetime_value_high` onward is absent (13 items), so the customer-created definition slides into the slot the next standard definition should occupy. Replay: `$.Items[38].CalculatedAttributeName: value_mismatch (expected '_lifetime_value_high', got '<customer-created name>')`, `$.Items[38].Description: missing (expected "Returns true if a customer's total order value exceeds the high lifetime value threshold.", got None)`, `$.Items[38].DisplayName: value_mismatch (expected 'High lifetime value', got '<customer-created display name>')`, and `$.Items[39]` through `$.Items[51]` entirely `missing` — the expected ones being `_lifetime_value_low` ("Low lifetime value"), `_max_scroll_percentage` ("Maximum scroll depth percentage"), `_max_session_duration` ("Maximum session duration"), `_maximum_hold_time` ("Customer's maximum hold time"), `_most_frequent_channel` ("Most frequent channel") and the remainder of the standard set.
Why: a client that reads the standard calculated attributes to pick one to reference (a segment dimension, a profile-enrichment rule, a console-style attribute picker) cannot see any attribute past `_lifetime_value_high`; referencing one of them then fails as if it did not exist, and code that walks the page by index (or asserts the standard set is present before using it) reads a customer-created attribute where a standard one belongs. The name/DisplayName/Description triple is the only thing identifying a standard attribute, so a partially-seeded set is indistinguishable from a domain whose attributes were deleted.
Fix: the domain-creation state seeding for customer-profiles (the table of standard calculated attribute definitions the domain is initialised with) plus the ordering applied in ListCalculatedAttributeDefinitions' handler — the set is truncated, not mis-serialized; the missing entries need their DisplayName/Description/Status(COMPLETED)/Tags({}) as AWS defines them.
Traces: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5.

Cause 2 of 4 — the ResourceNotFoundException message for an absent domain is worded differently from AWS's.
AWS: Smithy: ListUploadJobs GET /domains/{DomainName}/upload-jobs, errors include ResourceNotFoundException (client, httpError 404) whose only member is Message. Recorded behavior for the text: AWS answers 404 with `Message` = the fixed text `Domain with name ` + the requested DomainName + ` not found`. The fixed part is "Domain with name" and the trailing "not found"; the only variable part is the domain name copied from the request's {DomainName} label.
Emulator: answers the right status (404) and shape but the wrong text — `$.Message: value_mismatch (expected 'Domain with name <domainName> not found', got 'Domain with name <domainName> could not be found')`. It renders "could not be found" where AWS renders "not found".
Why: an HTTP status, an error code and an error message are requirements. Clients and test suites that match on the not-found message (log-scrapers, retry/branching logic keyed on the reason string, fixtures asserting the exact error text) do not match AWS's text, so a domain-absent condition is reported as an unrecognised failure. The divergence is in the fixed text, not in a per-run value.
Emulator status/code are correct; only the message text diverges.
Fix: the not-found error constructor shared by the domain-scoped handlers in the customer-profiles crate (the message template for ResourceNotFoundException on a missing domain) — it must read "Domain with name {name} not found".
Traces: customer-profiles-list-upload-jobs-shows-a-created-job-until-its-domain-is-deleted#task#5 (cluster of 2: also customer-profiles-list-upload-jobs-shows-a-created-job-until-its-domain-is-deleted#task#7).

Cause 3 of 4 — UpdateDomain returns a DeadLetterQueueUrl on an authority the emulator does not serve.
AWS: Smithy: UpdateDomain PUT /domains/{DomainName} -> 200, output member `DeadLetterQueueUrl` (target sqsQueueUrl, @length 0..255). Recorded behavior only for its form: the URL is an SQS queue URL over the SQS service endpoint the caller can reach, i.e. scheme + the SQS authority the caller addresses + `/<accountId>/<queueName>`; only account id and queue name come from the request/state, and a concrete host/port from one recording is not part of the requirement.
Emulator: answers 200 and echoes a DeadLetterQueueUrl whose authority is the synthesized `sqs.<region>.localhost:<port>` name the emulator does not answer on — replay grades `$.DeadLetterQueueUrl: host_not_own`, the host in the value is not one the serving endpoint owns.
Why: a client wires a domain's dead-letter queue and then polls that URL for rejected ingestion records; the URL it is handed back cannot be dialled, so the DLQ is unreadable and rejected objects are silently unobservable.
Fix: the DeadLetterQueueUrl rendering on the domain path in the customer-profiles crate (UpdateDomain's handler/serializer and the value it persists into domain state) — the authority must be derived from the authority the emulator is reached on, not synthesized. Hypothesis: the stored value originates from the SQS CreateQueue response in the same fixture, so this cause rides on the same unserved authority reported for SQS itself in open issue `20270101T020403Z-sqs-queue-urls-announce-an-authority-the-emulator.md`; that issue claims only SQS's own response members (its Issue-Key lines cover sqs CreateQueue/GetQueueUrl/ListQueues/ListDeadLetterSourceQueues) and does NOT cover these customer-profiles keys, so it does not close this cause — but fixing the shared URL builder may resolve both.
Traces: customer-profiles-update-domain-persists-a-new-default-expiration#task#3.

Cause 4 of 4 — GetDomain returns the same DeadLetterQueueUrl on the unserved authority.
AWS: Smithy: GetDomain GET /domains/{DomainName} -> 200, output member `DeadLetterQueueUrl` (sqsQueueUrl, @length 0..255); as cause 3, the read-back URL is on an SQS endpoint the caller can reach.
Emulator: answers 200 and reads back the stored value with the `sqs.<region>.localhost:<port>` authority — `$.DeadLetterQueueUrl: host_not_own`.
Why: as cause 3, on the read path — a client that inspects an existing domain's configuration (rather than the one that wrote it) is given the same undialable address, so even a reconciliation pass cannot reach the configured dead-letter queue.
Fix: as cause 3 (same rendering/stored value, reached from GetDomain's handler); listed separately because replay clusters it as its own key on its own operation.
Traces: customer-profiles-update-domain-persists-a-new-default-expiration#task#4.

Open issues that do NOT cover these: `20270101T002015Z-customer-profiles-batchputprofileobject-reports-a-generic-object-is.md` concerns BatchPutProfileObject's item-level message, `20261223T125041Z-customer-profiles-2-net-new-causes-batchgetintentforprofile-generates.md` concerns BatchGetIntentForProfile, and the two cloudformation__customer-profiles issues concern CloudFormation resource types — none carries the replay keys above.

## Evidence
Replay of trace set simparity-wire-aws-v1: emulator_up true ("/__admin/health answered 200 and the :33253 data listener accepts"), steps_total 623, steps_passed 582, steps_mismatched 41, divergence_count 5, score_pct 93.4. Four of the five clusters are customer-profiles and unowned (the fifth, sqs CreateQueue $.QueueUrl, is owned_by 20270101T020403Z-sqs-queue-urls-announce-an-authority-the-emulator.md and is excluded here).

Cause 1 — customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5, ListCalculatedAttributeDefinitions, status 200 expected / 200 actual, verdict mismatch:
  $.Items[38].CalculatedAttributeName: value_mismatch (expected '_lifetime_value_high', got the customer-created definition's name)
  $.Items[38].Description: missing (expected "Returns true if a customer's total order value exceeds the high lifetime value threshold.", got None)
  $.Items[38].DisplayName: value_mismatch (expected 'High lifetime value', got the customer-created display name)
  $.Items[39]: missing (expected {CalculatedAttributeName: '_lifetime_value_low', Description: "Returns true if a customer's total order value is below the low lifetime value threshold.", DisplayName: 'Low lifetime value', Status: 'COMPLETED', Tags: {}, CreatedAt/LastUpdatedAt shaped-not-asserted})
  $.Items[40]: missing (expected '_max_scroll_percentage' / 'Maximum scroll depth percentage' / "Returns the maximum scroll depth percentage for the customer.")
  $.Items[41]: missing (expected '_max_session_duration' / 'Maximum session duration' / "Returns the maximum session duration of the customer.")
  $.Items[42]: missing (expected '_maximum_hold_time' / "Customer's maximum hold time" / "Returns customer's maximum hold time for voice calls in the past month.")
  $.Items[43]: missing (expected '_most_frequent_channel' / 'Most frequent channel' / "Returns customer's frequently used communication channel. Channels include voice, chat, task.")
  ... through $.Items[51]: missing
  divergence_key: service=customer-profiles|ListCalculatedAttributeDefinitions|status=200->200|keys=$.Items[38].CalculatedAttributeName,...,$.Items[51]
  Net: 52 items expected, 39 returned — the standard definitions from '_lifetime_value_high' onward are absent and the customer-created definition occupies index 38.

Cause 2 — customer-profiles-list-upload-jobs-shows-a-created-job-until-its-domain-is-deleted#task#5, ListUploadJobs, status 404 expected / 404 actual, verdict mismatch [2 affected steps: task#5 and task#7]:
  $.Message: value_mismatch (expected 'Domain with name <domainName> not found', got 'Domain with name <domainName> could not be found')
  Fixed text diverges ("not found" vs "could not be found"); the domain name is the request's {DomainName} label and is the only variable part.

Cause 3 — customer-profiles-update-domain-persists-a-new-default-expiration#task#3, UpdateDomain, status 200 both, verdict mismatch:
  $.DeadLetterQueueUrl: host_not_own — the authority in the returned URL ('sqs.<region>.localhost:<port>') is not one the serving emulator owns.

Cause 4 — customer-profiles-update-domain-persists-a-new-default-expiration#task#4, GetDomain, status 200 both, verdict mismatch:
  $.DeadLetterQueueUrl: host_not_own — same unserved authority on the read-back.

Model basis (services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/smithy-model/com-amazonaws-customerprofiles-customerprofiles-20200815.json): ListCalculatedAttributeDefinitions -> 200 {Items, NextToken}, errors {AccessDenied 403, BadRequest 400, InternalServer 500, ResourceNotFound 404, Throttling 429}; ListUploadJobs -> 200 {Items, NextToken}, same error set including ResourceNotFoundException 404; UpdateDomain PUT /domains/{DomainName} and GetDomain GET /domains/{DomainName} both return DeadLetterQueueUrl (target sqsQueueUrl, @length 0..255). No trait fixes the URL authority or the standard-attribute set, so those are recorded behavior only.

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout.
2. replay_wire_corpus() over trace set simparity-wire-aws-v1.
3. Cause 1: fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5 — GET /domains/{DomainName}/calculated-attributes on a freshly created domain that also has one customer-created calculated attribute; count $.Items (39 returned vs 52 expected) and look for '_lifetime_value_high', '_lifetime_value_low', '_max_scroll_percentage', '_max_session_duration', '_maximum_hold_time', '_most_frequent_channel' — none are present, and $.Items[38] is the customer-created definition instead of '_lifetime_value_high'.
4. Cause 2: fixture customer-profiles-list-upload-jobs-shows-a-created-job-until-its-domain-is-deleted, steps task#5 and task#7 — call ListUploadJobs on a domain name that has been deleted; the response is 404 ResourceNotFoundException but $.Message reads 'Domain with name <name> could not be found' instead of AWS's 'Domain with name <name> not found'.
5. Causes 3-4: fixture customer-profiles-update-domain-persists-a-new-default-expiration, steps task#3 (UpdateDomain) and task#4 (GetDomain) — after the setup creates an SQS queue and the domain is updated with it as DeadLetterQueueUrl, read $.DeadLetterQueueUrl on both responses and compare its authority to the authority the emulator is reached on (and attempt to connect to it): it is the synthesized 'sqs.<region>.localhost:<port>' name the emulator does not serve.
