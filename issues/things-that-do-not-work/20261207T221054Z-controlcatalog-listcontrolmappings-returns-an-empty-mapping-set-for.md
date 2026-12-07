Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-control-mappings
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-control-mappings
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListControlMappings|2xx->2xx|$.ControlMappings[*]
Issue-Commit: 416227b247223a884a35613073be6f81f1f65271

# controlcatalog ListControlMappings returns an empty mapping set for filtered controls

> _Note: this issue was identified against the code base at commit `416227b247223a884a35613073be6f81f1f65271`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListControlMappings

## Description
This issue bundles 10 causes that share ONE fault: when ListControlMappings is called with a `Filter.ControlArns` naming a single published control, the emulator answers HTTP 200 with a ControlMappings list that contains NONE of that control's published mappings. Every expected element compares as `missing (... got None)`, i.e. the emulator's list is empty (or far shorter than the first expected index), so a caller learns nothing about the control's framework, common-control or related-control relationships.

AWS: Smithy `ListControlMappings` -> POST /list-control-mappings, output member `ControlMappings` is REQUIRED (list of ControlMapping); input `Filter` is a `ControlMappingFilter` whose `ControlArns` list is documented as "A list of control ARNs to filter the mappings. When specified, only mappings associated with these controls are returned." `ControlMapping` has required `ControlArn`, required `MappingType` (enum) and required `Mapping` (union of `Framework` / `CommonControl` / `RelatedControl`). AWS therefore returns one ControlMapping element per published relationship of the filtered control, of all three mapping types. The specific relationship sets below are recorded behavior only (the model does not enumerate catalog content); each recorded response is the published mapping set for that control ARN.
Emulator: for each of the 10 filtered controls below the response is HTTP 200 with an empty / near-empty `ControlMappings`, so none of the expected FRAMEWORK, COMMON_CONTROL or RELATED_CONTROL elements is served.
Why: a client that uses ListControlMappings to build a compliance cross-walk ("which NIST / PCI / ISO framework items does this control satisfy, and which common controls and sibling controls does it relate to") gets a control that appears to satisfy nothing and relate to nothing. Audit-evidence and framework-coverage reports built on the emulator come out empty but successful, which is worse than an error because nothing signals the gap. Pagination is also affected: with an empty page the caller never follows NextToken.
Fix: the ListControlMappings handler's state/seed table for control mappings and the ControlArns filter path in that handler. The response envelope and status are correct, so this is a state/lookup gap, not a serializer defect: the filter resolves the control ARN to an empty mapping set instead of to the control's published relationships.
Traces: the 10 fixture steps named per cause below, all on fixture `controlcatalog-catalog-list-control-mappings`.

Cause 1 of 10: filter ControlArns=[arn:aws:controlcatalog:::control/45du52gha9l59sznumimptmcj].
  AWS: recorded response carries 13 ControlMappings elements, a mix of MappingType FRAMEWORK (e.g. Mapping.Framework {Name 'CRI-Profile-v2.2', Item 'PR.PS-04.01'}, {Name 'NIST-CSF-v1.1', Item 'PR.IP-6'}, {Name 'CIS-v8.0', Item '3.4'}, {Name 'SSAE-18-SOC-2-Oct-2023', Item 'C1.1'}, {Name 'PCI-DSS-v3.2.1', Item '3.1'}) and COMMON_CONTROL (e.g. Mapping.CommonControl.CommonControlArn arn:aws:controlcatalog:::common-control/cka0tukunopu3vqts04wqfq2z).
  Emulator: $.ControlMappings[0] through [12] all missing — the list is empty.
  Why: as above.
  Fix: as above.
  Traces: controlcatalog-catalog-list-control-mappings#task#5.

Cause 2 of 10: filter ControlArns=[arn:aws:controlcatalog:::control/55i15zi1ernedla1x1ymgz3gb].
  AWS: recorded response carries 6 elements, including FRAMEWORK {Name 'CRI-Profile-v2.2', Item 'PR.IR-03.01'}, {Name 'ACSC-ISM-02-Mar-2023', Item 'ISM-1579'}, {Name 'ISO-IEC-27001:2013-Annex-A', Item 'A.12.1.3'}, a RELATED_CONTROL to arn:aws:controlcatalog:::control/keijcuz1a7n70grfn62tb2jj with RelationType 'ALTERNATIVE', and a COMMON_CONTROL to .../common-control/dchokxd0zjgz3nmih9mal12jw.
  Emulator: $.ControlMappings[0]..[5] all missing.
  Why / Fix: as above. This cause shows RELATED_CONTROL mappings are lost too, not only FRAMEWORK ones.
  Traces: controlcatalog-catalog-list-control-mappings#task#6.

Cause 3 of 10: filter ControlArns=[arn:aws:controlcatalog:::control/5w9ie29h0nydz0kiqjaw8f5wg].
  AWS: recorded response carries 16 elements, including COMMON_CONTROL to .../common-control/30mf4xxk2johagsi97ynxz8ae and .../common-control/ez1ccu4xkxrmlekcvjqo3jk59, and FRAMEWORK {Name 'CMMC-Level2', Item 'CM.L2-3.4.2'}, {Name 'SSAE-18-SOC-2-Oct-2023', Item 'A1.1'}, {Name 'NIST-SP-800-171-r2', Item '3.4.2'}, {Name 'CCCS-Medium-Cloud-Control-May-2019', Item 'CM-6'}, {Name 'NIST-CSF-v1.1', Item 'PR.IP-3'}, {Name 'FedRAMP-r5', Item 'CM-6'}.
  Emulator: $.ControlMappings[0]..[15] all missing.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-control-mappings#task#7.

Cause 4 of 10: filter ControlArns=[arn:aws:controlcatalog:::control/6m6ffltyr8ddio6ocdabw8xak].
  AWS: recorded response carries 18 elements, including FRAMEWORK {Name 'AWS-WAF-v10', Item 'REL09-BP01'}, {Name 'NIST-SP-800-53-r5', Item 'CP-10(2)'}, {Name 'FedRAMP-r5', Item 'CP-9'}, {Name 'NIST-SP-800-53-r5', Item 'CP-9'}, {Name 'CRI-Profile-v2.2', Item 'RC.RP-01.01'}, {Name 'FedRAMP-r4', Item 'CP-9'} and COMMON_CONTROL to .../common-control/5nzyjix1vm9734750ghlfxew7 and .../common-control/69j1wukdrzz7wubby8863bwed.
  Emulator: $.ControlMappings[0]..[17] all missing. The same cluster also covers step task#10 of this fixture.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-control-mappings#task#8 (cluster also affects task#10).

Cause 5 of 10: filter ControlArns=[arn:aws:controlcatalog:::control/7e2vbhsghm8rh3nveq0kft19u].
  AWS: recorded response carries 11 elements, including FRAMEWORK {Name 'CRI-Profile-v2.2', Item 'PR.IR-04.02'}, {Name 'ACSC-ISM-02-Mar-2023', Item 'ISM-1580'}, {Name 'NIST-SP-800-53-r5', Item 'SI-13(5)'}, {Name 'AWS-WAF-v10', Item 'REL13-BP05'}, RELATED_CONTROL to .../control/dluqcbql2n5lgummqhdfjdntg (ALTERNATIVE) and .../control/22yu4cabtvco34emorco1lgiu (COMPLEMENTARY), and COMMON_CONTROL to .../common-control/dchokxd0zjgz3nmih9mal12jw.
  Emulator: $.ControlMappings[0]..[10] all missing.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-control-mappings#task#9.

Cause 6 of 10: filter ControlArns=[arn:aws:controlcatalog:::control/8s5b7drmv03d0viy7kzxzzy0y].
  AWS: recorded response carries 24 elements, including FRAMEWORK {Name 'FedRAMP-r5', Item 'CM-8'}, {Name 'CIS-v8.0', Item '1.1'}, {Name 'CIS-v7.1', Item '1.5'}, {Name 'NIST-SP-800-171-r2', Item '3.4.1'}, {Name 'PCI-DSS-v4.0', Item '12.5.1'}, {Name 'ACSC-ISM-02-Mar-2023', Item 'ISM-0336'}, {Name 'PCI-DSS-v3.2.1', Item '12.5.1'} and COMMON_CONTROL to .../common-control/gr180qll01cux9k41amnf002.
  Emulator: $.ControlMappings[0]..[23] all missing. The same cluster also covers step task#14.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-control-mappings#task#11 (cluster also affects task#14).

Cause 7 of 10: filter ControlArns=[arn:aws:controlcatalog:::control/9ie52b5sd3nrjl5lu7j0bxrwm].
  AWS: recorded response carries 38 elements — the largest mapping set in this fixture — including FRAMEWORK {Name 'SSAE-18-SOC-2-Oct-2023', Item 'CC6.1'}, {Name 'CIS-v8.0', Item '4.1'}, {Name 'NIST-CSF-v1.1', Item 'PR.DS-2'}, {Name 'CCCS-Medium-Cloud-Control-May-2019', Item 'SC-12'}, {Name 'NIST-SP-800-53-r5', Item 'SC-17'}, {Name 'CMMC-Level2', Item 'SC.L2-3.13.11'}, {Name 'FedRAMP-r4', Item 'SC-8 (1)'}, {Name 'FedRAMP-r5', Item 'SC-12'}.
  Emulator: $.ControlMappings[0]..[37] all missing.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-control-mappings#task#12.

Cause 8 of 10: filter ControlArns=[arn:aws:controlcatalog:::control/a9mpmzqyklwdbinywnq7eyq7j].
  AWS: recorded response carries 26 elements, including FRAMEWORK {Name 'ACSC-Essential-Eight-Nov-2022', Item 'ACSC-EE-ML1-8.1'}, {Item 'ACSC-EE-ML2-8.3'}, {Item 'ACSC-EE-ML3-8.1'}, {Name 'PCI-DSS-v3.2.1', Item '9.5.1'}, {Name 'FedRAMP-r4', Item 'CP-9 (5)'}, {Name 'CCCS-Medium-Cloud-Control-May-2019', Item 'SI-12'}, a RELATED_CONTROL to .../control/aoi5jz1831bcn8vt9kt40x2fi (COMPLEMENTARY) and COMMON_CONTROL to .../common-control/5nzyjix1vm9734750ghlfxew7.
  Emulator: $.ControlMappings[0]..[25] all missing.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-control-mappings#task#13.

Cause 9 of 10: filter ControlArns=[arn:aws:controlcatalog:::control/bkgka7c3b9hdcd9p20oz9r3gl].
  AWS: recorded response carries 20 elements, including FRAMEWORK {Name 'CIS-v8.0', Item '3.11'}, {Name 'CIS-v7.1', Item '14.8'}, {Name 'ISO-IEC-27001:2013-Annex-A', Item 'A.18.1.3'}, {Name 'FedRAMP-r5', Item 'SC-28 (1)'}, {Name 'ACSC-ISM-02-Mar-2023', Item 'ISM-1059'}, {Name 'FedRAMP-r4', Item 'SC-28 (1)'}, {Name 'CRI-Profile-v2.2', Item 'PR.DS-01.01'} and a RELATED_CONTROL to .../control/do2podvuuqioqdro24fny7tbf (ALTERNATIVE).
  Emulator: $.ControlMappings[0]..[19] all missing.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-control-mappings#task#15.

Cause 10 of 10: filter ControlArns=[arn:aws:controlcatalog:::control/d7o0yrdebiz982oi8xk05la4i].
  AWS: recorded response carries 15 elements, including FRAMEWORK {Name 'CMMC-Level2', Item 'SC.L2-3.13.11'} and {Item 'SC.L2-3.13.16'}, {Name 'NIST-SP-800-171-r2', Item '3.13.16'} and {Item '3.13.11'}, {Name 'CCCS-Medium-Cloud-Control-May-2019', Item 'SC-28(1)'}, {Name 'ISO-IEC-27001:2013-Annex-A', Item 'A.13.2.3'} and {Item 'A.18.1.3'}, and COMMON_CONTROL to .../common-control/8h6ihjjoy6hwwk7sba1ex4yr4.
  Emulator: $.ControlMappings[0]..[14] all missing.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-control-mappings#task#17.

Relation to open issues: no open issue covers ListControlMappings at all — the open controlcatalog issues are about GetControl ("controlcatalog GetControl serves an incomplete control catalog: unknown-ARN 404s and a fixed region set"), ListControls (four issues) and ListCommonControls/ListObjectives. The replay reported all 10 clusters above as unowned. A companion bundle, "controlcatalog ListControlMappings serves wrong and misordered ControlMappings entries", covers the eight remaining ListControlMappings clusters where the emulator DOES return elements but the wrong ones; both must be closed for this operation to be faithful.

## Evidence
All 10 clusters are verdict=mismatch with expected_status 200 and actual_status 200: the status line and response envelope are correct, only the `$.ControlMappings` contents diverge. Every divergent key reports `missing (expected {...}, got None)`, i.e. the emulator served no element at that index.

1. task#5  control 45du52gha9l59sznumimptmcj — divergent keys $.ControlMappings[0]..[12] (13 of 13 missing). Example: expected {'ControlArn': 'arn:aws:controlcatalog:::control/45du52gha9l59sznumimptmcj', 'Mapping': {'Framework': {'Item': 'PR.PS-04.01', 'Name': 'CRI-Profile-v2.2'}}, 'MappingType': 'FRAMEWORK'}, got None.
2. task#6  control 55i15zi1ernedla1x1ymgz3gb — $.ControlMappings[0]..[5] (6 of 6 missing). Includes expected {'Mapping': {'RelatedControl': {'ControlArn': 'arn:aws:controlcatalog:::control/keijcuz1a7n70grfn62tb2jj', 'RelationType': 'ALTERNATIVE'}}, 'MappingType': 'RELATED_CONTROL'}, got None.
3. task#7  control 5w9ie29h0nydz0kiqjaw8f5wg — $.ControlMappings[0]..[15] (16 missing).
4. task#8  control 6m6ffltyr8ddio6ocdabw8xak — $.ControlMappings[0]..[17] (18 missing); affected_count 2 (also task#10).
5. task#9  control 7e2vbhsghm8rh3nveq0kft19u — $.ControlMappings[0]..[10] (11 missing).
6. task#11 control 8s5b7drmv03d0viy7kzxzzy0y — $.ControlMappings[0]..[23] (24 missing); affected_count 2 (also task#14).
7. task#12 control 9ie52b5sd3nrjl5lu7j0bxrwm — $.ControlMappings[0]..[37] (38 missing).
8. task#13 control a9mpmzqyklwdbinywnq7eyq7j — $.ControlMappings[0]..[25] (26 missing).
9. task#15 control bkgka7c3b9hdcd9p20oz9r3gl — $.ControlMappings[0]..[19] (20 missing).
10. task#17 control d7o0yrdebiz982oi8xk05la4i — $.ControlMappings[0]..[14] (15 missing).

Model citation: smithy_query operation=ListControlMappings -> POST /list-control-mappings, http code 200, output `ControlMappings` required list, paginated {inputToken NextToken, outputToken NextToken, pageSize MaxResults, items ControlMappings}, MaxResults range 1..1000, errors AccessDeniedException 403 / InternalServerException 500 / ThrottlingException 429 / ValidationException 400. smithy_query shape=ControlMappingFilter -> `ControlArns` length 1..1, "When specified, only mappings associated with these controls are returned". smithy_query shape=ControlMapping -> required `ControlArn`, required `MappingType` enum, required `Mapping`; shape=Mapping -> union of `Framework` (FrameworkMappingDetails), `CommonControl` (CommonControlMappingDetails), `RelatedControl` (RelatedControlMappingDetails).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the bound wire corpus (trace set simparity-wire-aws-v1) with replay_wire_corpus().
2. Fixture `controlcatalog-catalog-list-control-mappings` drives POST /list-control-mappings (controlcatalog ListControlMappings), one step per control, each supplying Filter.ControlArns with a single published control ARN.
3. For the representative, run step `task#5` (Filter.ControlArns=[arn:aws:controlcatalog:::control/45du52gha9l59sznumimptmcj]). The emulator answers HTTP 200 but `ControlMappings` carries none of the 13 recorded mappings — every index 0..12 compares as missing/None.
4. Repeat for steps task#6, task#7, task#8 (and task#10), task#9, task#11 (and task#14), task#12, task#13, task#15 and task#17 of the same fixture, each with the control ARN listed in the evidence. In each the whole recorded mapping set is absent.
5. Because the status is 200 and `ControlMappings` is a well-formed (empty) list, the divergence is only visible by comparing the list contents against the recorded response — never by status or by a client-side deserialization error.
