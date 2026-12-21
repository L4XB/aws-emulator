Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53.list-hosted-zones-entry-matches-get-hosted-zone-for-public-and-private-zones route53.route53-ip-based-sibling-naming-a-second-cidr-collection-rejected route53.rrset-protection-request-over-one-hundred-entries-rejected
Issue-Shape-Id: com.amazonaws.route53#AWSDnsV20130401
Issue-Key: route53.list-hosted-zones-entry-matches-get-hosted-zone-for-public-and-private-zones|_settle#25|Timeout|time.sleep(2.0)
Issue-Key: route53.route53-ip-based-sibling-naming-a-second-cidr-collection-rejected|run#15|AssertionError|assert got == expected, f"sibling on a second collection: want {expected!r}, got {got!r}"
Issue-Key: route53.rrset-protection-request-over-one-hundred-entries-rejected|run#14|AssertionError|assert (code, message) == ("InvalidInput", want), f"empty create: {code!r} {message!r}"
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 6856d38758ae1efbc999016f9be28d4df1eaae8e

# route53: 3 net-new causes — ListHostedZones projects an abridged HostedZone that disagrees with GetHostedZone, the CIDR-collection change refusal is reworded and names the wrong SetIdentifier, and the empty-Protections schema refusal reports the wrong columnNumber

> _Note: this issue was identified against the code base at commit `6856d38758ae1efbc999016f9be28d4df1eaae8e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListHostedZones

## Description
Three net-new root causes in the Route 53 emulator, all grounded in failing behavioral checks that no open issue owns and that the replay report does not mark ALREADY FILED or OWNED. All three must be closed before this issue is submitted.

=== Cause 1 of 3: ListHostedZones reports a DIFFERENT HostedZone for a zone than GetHostedZone does — the row's Config drops HostedZoneTier and its Features container drops ChangeHistory and ChangeGuardrails while adding PublicDNSFallbackStatus to public zones ===
Failing check: route53.list-hosted-zones-entry-matches-get-hosted-zone-for-public-and-private-zones

AWS: Smithy: ListHostedZones (GET /2013-04-01/hostedzone, 200) returns required HostedZones -> list of HostedZone — the SAME structure GetHostedZone (GET /2013-04-01/hostedzone/{Id}, 200) returns as its required HostedZone member. The model declares no listed-row variant of that shape and no member that is reported only by one of the two reads. HostedZoneConfig$HostedZoneTier's own documentation: "If you don't specify a tier when you create a hosted zone, Route 53 uses STANDARD. Route 53 always returns this value." HostedZone$Features is "the features configuration for the hosted zone, including accelerated recovery settings and status information", HostedZoneFeatures$PublicDNSFallbackStatus is "the current status of public DNS fallback for the hosted zone" (CreateHostedZone$EnablePublicDNSFallback documents public DNS fallback as supported only for private hosted zones), and ResourceRecordSetCount is "the number of resource record sets in the hosted zone". So for one zone, every field both reads describe it by (CallerReference, Config, Features, Id, LinkedService, Name, ResourceRecordSetCount) must carry the same value in the account-wide listing as in the zone's own read; recorded behavior only for the per-member population, which the recording shows agreeing between the two reads for a public zone holding one added TXT record (count 3) and for a private zone (count 2).

Emulator: the listing is deliberately projected through a SECOND, abridged projection. state.rs StoredZone::to_listed_hosted_zone overrides the row's `config` with to_listed_hosted_zone_config (which sets `hosted_zone_tier: None`, so a row reports NO tier while GetHostedZone reports Some(tier)) and its `features` with listed_features (which sets `change_history: None` and `change_guardrails: None`, where single_zone_features/to_hosted_zone_features report Some for both, and sets `public_dns_fallback_status: Some(...)` unconditionally, where the single-zone projection reports it only for a private zone). Consequently the ListHostedZones entry can NEVER equal the GetHostedZone HostedZone for the same zone: the check polls the two reads for agreement and is killed at the suite's 60 s cap ("Error: Check timed out after 60.0s") with every pre-poll assertion on GetHostedZone (name, caller reference, comment, PrivateZone, ResourceRecordSetCount 3 and 2, LinkedService absent) having passed — which locates the divergence precisely in the listing's projection, not in the single-zone read.

Why: a client that enumerates zones with ListHostedZones (the paginator every console, Terraform-style importer and inventory tool uses) reads a zone's state and gets a different answer than it would from GetHostedZone on the same zone — no tier at all for a field AWS documents as always returned, no Change History or guardrail status, and a public-DNS-fallback status on public zones that have no such feature. Code that caches the listing and compares it against a later single-zone read sees permanent spurious drift, and code that reads the tier off the listing to decide whether change history is available concludes the field is unset for every zone.

Fix: the account-wide listing's zone projection in the Route 53 state store — StoredZone::to_listed_hosted_zone / to_listed_hosted_zone_config / listed_features in services/service-com-amazonaws-route53-awsdnsv20130401/src/state.rs — must project a zone exactly as the single-zone read does (to_hosted_zone / to_hosted_zone_config / single_zone_features), so one zone has ONE representation across reads.

Traces: route53.list-hosted-zones-entry-matches-get-hosted-zone-for-public-and-private-zones. Code citations: services/service-com-amazonaws-route53-awsdnsv20130401/src/state.rs lines 1242-1300 (to_hosted_zone, to_listed_hosted_zone, to_listed_hosted_zone_config, to_hosted_zone_config), 1332-1352 (listed_features / single_zone_features), 1384-1403 (to_hosted_zone_features); services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/list_hosted_zones.rs lines 250-259 (the page maps StoredZone::to_listed_hosted_zone); services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/get_hosted_zone.rs lines 157-158.

=== Cause 2 of 3: the InvalidChangeBatch problem for an IP-based record set joining a group that already routes through another CIDR collection is reworded and names the SUBMITTED record's SetIdentifier instead of the one already at the name ===
Failing check: route53.route53-ip-based-sibling-naming-a-second-cidr-collection-rejected

AWS: Smithy: ChangeResourceRecordSets (POST /2013-04-01/hostedzone/{HostedZoneId}/rrset) declares InvalidChangeBatch (400), whose Message carries the bracketed list of per-change problems; CidrRoutingConfig requires CollectionId (UUID pattern) and LocationName, and "a LocationName with an asterisk '*' can be used to create a default CIDR record". The recorded refusal for a CREATE of a second member at one name and type naming a DIFFERENT collection is code InvalidChangeBatch with Message `[RRSet with DNS name <name>, type <type>, SetIdentifier <set identifier of the record ALREADY at that name and type>, and routing to CidrCollectionId=<the submitted CollectionId> CidrLocationId=<the submitted LocationName> cannot be created because a CIDR RRSets with a different collection id (<the collection id the existing sibling routes through>) already exist]`. Fixed text (AWS's own wording, ungrammatical plural included, and with NO trailing full stop before the closing bracket): `RRSet with DNS name `, `, type `, `, SetIdentifier `, `, and routing to CidrCollectionId=`, ` CidrLocationId=`, ` cannot be created because a CIDR RRSets with a different collection id (`, `) already exist`. Variable parts: the record name and type from the request, the SetIdentifier read out of the EXISTING sibling in the zone, the submitted CollectionId and LocationName from the request, and the existing sibling's CollectionId read out of state.

Emulator: same code (InvalidChangeBatch) and same leading clause, but the trailing clause is reworded and the existing collection id is omitted entirely, and the SetIdentifier echoed is the one on the record being created rather than the one already in the zone. Replayed: want `...SetIdentifier via-north, and routing to CidrCollectionId=<second> CidrLocationId=south cannot be created because a CIDR RRSets with a different collection id (<first>) already exist`, got `...SetIdentifier via-south, and routing to CidrCollectionId=<second> CidrLocationId=south cannot be created because a CIDR RRSet with the same name and type already exists with a different CidrCollectionId.` (note also the extra trailing period). The emulator's message template is built in cidr_collection_conflict, which formats set_identifier_of(record) — the staged record — and discards the sibling it just found.

Why: the whole diagnostic value of this refusal is telling the caller WHICH existing record set blocks the change and WHICH collection it is pinned to. A client (or operator) reading the emulator's message is told the identifier of the record it just submitted and is never told the collection id it must converge on, so an automated remediation that parses the message to move the group onto the existing collection cannot find the id; clients matching AWS's refusal text do not recognise the class at all.

Fix: the IP-based group's change-batch validation — cidr_collection_conflict in services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/change_resource_record_sets.rs — must report the conflicting SIBLING's SetIdentifier and its CollectionId and render AWS's sentence verbatim.

Traces: route53.route53-ip-based-sibling-naming-a-second-cidr-collection-rejected. Code citations: services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/change_resource_record_sets.rs lines 1106-1134 (cidr_collection_conflict and its message), 2306-2318 (where it is applied per staged record set).

=== Cause 3 of 3: the XML schema refusal for an empty Protections list reports a columnNumber that is not where the offending element begins in the request body ===
Failing check: route53.rrset-protection-request-over-one-hundred-entries-rejected

AWS: Smithy: CreateResourceRecordSetProtections (POST /2013-04-01/hostedzone/{HostedZoneId}/rrsetprotection) and DeleteResourceRecordSetProtections (POST .../rrsetprotection/delete) both declare Protections @required @length min 1 (targets ResourceRecordSetProtectionConfigBatch / ResourceRecordSetProtectionKeyBatch) and InvalidInput (400). A request carrying an EMPTY `<Protections />` element is refused by Route 53's XML schema validator: 400 InvalidInput with Message `Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; lineNumber: 1; columnNumber: <column>; cvc-complex-type.2.4.b: The content of element 'Protections' is not complete. One of '{"https://route53.amazonaws.com/doc/2013-04-01/":<expected child>}' is expected.` Fixed text: the whole template, with `<expected child>` being ResourceRecordSetProtectionConfig for the create and ResourceRecordSetProtectionKey for the delete. Variable parts derived from the REQUEST BODY: lineNumber (1 for a single-line body) and columnNumber — the 1-based column at which the incomplete `Protections` element begins in the body as sent. The wire corpus shows the same renderer elsewhere producing body-dependent columns (e.g. columnNumber 118661 for a 1001-element ChangeCidrCollection body), so the column tracks the body and is not a constant.

Emulator: status (400), code (InvalidInput) and every word of the template are correct, but the column is wrong: for a body whose `<Protections />` element began at column 97 the emulator answered `columnNumber: 113`. Replayed: `AssertionError: empty create: 'InvalidInput' 'Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; lineNumber: 1; columnNumber: 113; cvc-complex-type.2.4.b: The content of element \'Protections\' is not complete. One of \'{"https://route53.amazonaws.com/doc/2013-04-01/":ResourceRecordSetProtectionConfig}\' is expected.'` — the check computes the expected column from the very body it captured on the wire, so the body is the ground truth here. Hypothesis: the renderer points at the position just PAST the end of the empty element (the offset differs from the element's start by about the element's own 15-character length) instead of at its start, or derives the column from a fixed prefix rather than from the body.

Why: a client that classifies this refusal by parsing the schema message — or an operator locating the offending element in a request body by the column the service reports — is sent to the wrong place in its own request. Because the check aborts on this first assertion, the rest of the protections-batch contract it covers (the `A request may contain at most 100 protections; 101 were provided.` InvalidInput for 101 entries on both create and delete, the full 100-entry create/delete round trip, and that a refused batch changes no protection) is never exercised in any replay.

Fix: the REST-XML input-validation stage that renders the `Invalid XML ; ... cvc-complex-type.2.4.b` refusal for a required list below its minimum length — the shared schema-validation refusal renderer the route53 crate's Protections handlers go through (services/service-com-amazonaws-route53-awsdnsv20130401/src/ops/create_resource_record_set_protections.rs and .../delete_resource_record_set_protections.rs reach it before `handle` runs) — must compute columnNumber from the offending element's own start position in the received body.

Traces: route53.rrset-protection-request-over-one-hundred-entries-rejected. Related but NOT covering: open issue 20261217T123620Z-route53-constraint-refusals-use-a-generic-validation-sentence.md (constraint refusals rendered as a generic SDK validation sentence instead of the schema message) and 20261217T123620Z-route53-record-set-protection-batch-refusals-omit-the.md (the per-entry Errors list of the BATCH refusal); neither carries this check's replay key and neither is about the column of the schema message.

## Evidence
Suite: simparity-behavioral-aws-v1, 286/352 passed. Of the 66 failing checks, 63 are marked ALREADY FILED / OWNED by an open issue; these 3 are the net-new remainder, all under the `route53` service heading.

Cause 1 of 3 — ListHostedZones vs GetHostedZone:
  [mismatch] route53.list-hosted-zones-entry-matches-get-hosted-zone-for-public-and-private-zones
    Error: Check timed out after 60.0s
  The check reads a public zone (one added TXT record) and a private zone, asserts GetHostedZone's
  CallerReference/Name/Comment/PrivateZone/ResourceRecordSetCount (3 and 2)/absent LinkedService —
  all of which pass — then polls (120 s budget, 2 s pause) until each ListHostedZones entry equals
  GetHostedZone's HostedZone over {CallerReference, Config, Features, Id, LinkedService, Name,
  ResourceRecordSetCount}. That condition is unsatisfiable by construction:
    GetHostedZone row:     Config{Comment, PrivateZone, HostedZoneTier: Some(tier)},
                           Features{AcceleratedRecoveryStatus?, ChangeHistory: Some, ChangeGuardrails: Some,
                                    PublicDNSFallbackStatus: Some only for a PRIVATE zone}
    ListHostedZones row:   Config{Comment, PrivateZone, HostedZoneTier: None},
                           Features{AcceleratedRecoveryStatus?, ChangeHistory: None, ChangeGuardrails: None,
                                    PublicDNSFallbackStatus: Some for EVERY zone}
  Expected (AWS/model): one HostedZone shape, same values from both reads; HostedZoneConfig$HostedZoneTier
  "Route 53 always returns this value".

Cause 2 of 3 — IP-based sibling naming a second CIDR collection:
  [mismatch] route53.route53-ip-based-sibling-naming-a-second-cidr-collection-rejected
    check_route53_route53_ip_based_sibling_naming_a_second_cidr_collection_rejected.py line 135
    AssertionError: sibling on a second collection:
      want ('InvalidChangeBatch', '[RRSet with DNS name split.<zone apex>., type A, SetIdentifier via-north,
            and routing to CidrCollectionId=<second collection> CidrLocationId=south cannot be created because
            a CIDR RRSets with a different collection id (<first collection>) already exist]')
      got  ('InvalidChangeBatch', '[RRSet with DNS name split.<zone apex>., type A, SetIdentifier via-south,
            and routing to CidrCollectionId=<second collection> CidrLocationId=south cannot be created because
            a CIDR RRSet with the same name and type already exists with a different CidrCollectionId.]')
  Three differences: the SetIdentifier is the submitted record's (via-south) instead of the existing
  sibling's (via-north); the trailing clause is reworded and omits the existing collection id; a trailing
  full stop is added. Status/code are correct. Source: cidr_collection_conflict formats
  set_identifier_of(record) and drops the sibling returned by surviving_group(...).find(...).

Cause 3 of 3 — empty Protections list:
  [mismatch] route53.rrset-protection-request-over-one-hundred-entries-rejected
    check_route53_rrset_protection_request_over_one_hundred_entries_rejected.py line 122
    AssertionError: empty create: 'InvalidInput' 'Invalid XML ; javax.xml.stream.XMLStreamException:
      org.xml.sax.SAXParseException; lineNumber: 1; columnNumber: 113; cvc-complex-type.2.4.b: The content
      of element 'Protections' is not complete. One of
      '{"https://route53.amazonaws.com/doc/2013-04-01/":ResourceRecordSetProtectionConfig}' is expected.'
  The expected message is identical except for columnNumber, which the check derives from the request body
  it captured on the wire (body.index("<Protections />") + 1 — column 97 for that body); the emulator
  answered 113. Everything after this assertion — the 101-entry InvalidInput
  "A request may contain at most 100 protections; 101 were provided." on create and delete, the 100-entry
  create/delete round trip, and the empty-delete refusal naming ResourceRecordSetProtectionKey — is never
  reached in any replay.

## Steps to Reproduce
Cause 1 of 3:
1. Boot the emulator. CreateHostedZone a public zone (Name <x>.example.test., a fresh CallerReference, HostedZoneConfig{Comment, PrivateZone:false}) and a private zone (PrivateZone:true, VPC of an EC2 VPC with DNS support and hostnames on).
2. ChangeResourceRecordSets one CREATE of a TXT record set in the public zone and wait for the change to be INSYNC.
3. GetHostedZone each zone and record HostedZone; then walk ListHostedZones (paginated) and pick the entries with the same Id.
   Expected: the listing entry equals GetHostedZone's HostedZone on CallerReference, Config, Features, Id, LinkedService, Name and ResourceRecordSetCount.
   Actual: the listing entry's Config has no HostedZoneTier, its Features has no ChangeHistory and no ChangeGuardrails, and the public zone's listing entry carries a PublicDNSFallbackStatus its own read does not; the agreement poll never converges and the check is killed at 60 s.
4. Replay: route53.list-hosted-zones-entry-matches-get-hosted-zone-for-public-and-private-zones.

Cause 2 of 3:
1. CreateCidrCollection twice (collection A with locations north=192.0.2.0/24 and south=198.51.100.0/24; collection B with south=203.0.113.0/24), populating both with ChangeCidrCollection PUT.
2. CreateHostedZone a public zone and CREATE one A record set at split.<apex> with SetIdentifier via-north and CidrRoutingConfig{CollectionId:A, LocationName:north}; wait for INSYNC.
3. ChangeResourceRecordSets a CREATE of a second A record set at the SAME name with SetIdentifier via-south and CidrRoutingConfig{CollectionId:B, LocationName:south}.
   Expected: 400 InvalidChangeBatch, Message `[RRSet with DNS name split.<apex>., type A, SetIdentifier via-north, and routing to CidrCollectionId=<B> CidrLocationId=south cannot be created because a CIDR RRSets with a different collection id (<A>) already exist]` — the SetIdentifier of the record ALREADY there and the collection id it routes through.
   Actual: the same code, but `SetIdentifier via-south` (the submitted one) and the trailing clause `because a CIDR RRSet with the same name and type already exists with a different CidrCollectionId.`, naming no collection id.
4. Replay: route53.route53-ip-based-sibling-naming-a-second-cidr-collection-rejected.

Cause 3 of 3:
1. CreateHostedZone a zone and take its bare id.
2. With client-side parameter validation disabled, call CreateResourceRecordSetProtections with HostedZoneId=<id> and Protections=[] so the body carries an empty `<Protections />` element; capture the body actually sent.
   Expected: 400 InvalidInput, Message `Invalid XML ; javax.xml.stream.XMLStreamException: org.xml.sax.SAXParseException; lineNumber: 1; columnNumber: <1-based column where `<Protections />` starts in that body>; cvc-complex-type.2.4.b: The content of element 'Protections' is not complete. One of '{"https://route53.amazonaws.com/doc/2013-04-01/":ResourceRecordSetProtectionConfig}' is expected.`
   Actual: the identical message with columnNumber 113, which is not where that element begins in the body (97 for the body the replay captured).
3. Repeat for DeleteResourceRecordSetProtections with Protections=[]; the expected child is ResourceRecordSetProtectionKey.
4. After the column is correct, the rest of the check exercises the 101-entry refusal (`A request may contain at most 100 protections; 101 were provided.`) and the 100-entry create/delete round trip, none of which is reached today.
5. Replay: route53.rrset-protection-request-over-one-hundred-entries-rejected.
