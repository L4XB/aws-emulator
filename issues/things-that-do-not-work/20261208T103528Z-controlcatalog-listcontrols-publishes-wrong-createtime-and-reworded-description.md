Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-controls-aws-config-configrule
Issue-Step: task#149
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-controls-aws-config-configrule
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/1m3wi9y66gi199vwyqmu4lm4l"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/9msdhdahlvjr0j2jj6kguvzyn"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/9msdhdahlvjr0j2jj6kguvzyn"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/n761ztipe2x0pp5mgaid4dnn"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/6qg13kdauc354l7fv9aowjnkk"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/bp9l5hn2iig6rjuabn3xvwkf1"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/bp9l5hn2iig6rjuabn3xvwkf1"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/5cnql6so7p7bs0khdjodjr9e2"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/5cnql6so7p7bs0khdjodjr9e2"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/6u0kww8esj0lcjf72i3duupeu"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/ld3b6fk2215jn9op0jlk15e2"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/b11dsp1kbt9r0e3wbju3sayip"].CreateTime
Issue-Commit: aff2215ca18bf49f27fba7970754b88c72cd1638

# controlcatalog ListControls publishes wrong CreateTime and reworded Description for nine Config-rule controls

> _Note: this issue was identified against the code base at commit `aff2215ca18bf49f27fba7970754b88c72cd1638`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListControls

## Description
ListControls answers 200 with a Controls page whose per-control catalog payload is locally authored rather than the catalog record AWS publishes for that control ARN. Nine net-new causes, all on operation ListControls of service controlcatalog, all for controls whose Implementation.Type is AWS::Config::ConfigRule. Every cause is the same shared fault in two shapes: (a) ControlSummary.CreateTime for a given control ARN is a value the emulator derives rather than the control's published release timestamp, and (b) ControlSummary.Description for a given control ARN is an emulator paraphrase of the published description instead of the published sentence. The HTTP status and the response envelope are correct in all nine; only the member values of the addressed catalog records diverge.

GENERAL SHAPE OF THE DEFECT
AWS: Smithy model services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json, shape ControlSummary. CreateTime targets Timestamp and is documented as "A timestamp that notes the time when the control was released (start of its life) as a governance capability in Amazon Web Services" - i.e. a fixed property of the published control, identical on every call and in every account/region, not a value computed from anything in the request or from emulator state. Description is a @required String documented as "A description of the control, as it may appear in the console. Describes the functionality of the control" - for an AWS Config managed-rule control this is the published rule description verbatim, including its "The rule is NON_COMPLIANT if ..." clause. Both members are keyed by ControlSummary.Arn (pattern ^arn:(aws(?:[-a-z]*)?):(controlcatalog|controltower):[a-zA-Z0-9-]*::control/[0-9a-zA-Z_\-]+$), so the catalog record for a given ARN is what must match.
Emulator: for the nine control ARNs below the emulator serves a CreateTime that is some other control's / some other epoch's value, and for three of them also a re-worded Description. Values are self-consistent across runs, so this is authored catalog data, not a per-run timestamp.
Why: ControlCatalog is a read-only catalog API; clients use it as the source of truth for control identity, release date and console text. A client that keys a compliance inventory, a "controls released after date X" report, or console/report text off these members gets values that exist nowhere in AWS: release dates off by months to years (one is off by ~4.8 years) and descriptions whose NON_COMPLIANT condition wording differs from the published rule. Diffing an emulator-backed inventory against a real-account inventory reports spurious drift on exactly these rows.
Fix: the controlcatalog crate's ListControls catalog data source (the seeded control catalog records and the ControlSummary projection ListControls serializes), not the handler's filtering or pagination - the page composition, status and envelope are already right. CreateTime must be stored per published control ARN rather than derived, and Description must be stored as the published string rather than a paraphrase.

Cause 1 of 9: CreateTime for control/1m3wi9y66gi199vwyqmu4lm4l. AWS: recorded behavior only for this ARN's exact value; Smithy ControlSummary.CreateTime (Timestamp, release time of the control). Expected 1560384000.0. Emulator: 1653782400. Fix: seeded CreateTime for this catalog record. Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#149.

Cause 2 of 9: CreateTime and Description for control/9msdhdahlvjr0j2jj6kguvzyn (DAX cluster encryption). AWS: CreateTime expected 1594166400.0; Description expected "Checks if Amazon DynamoDB Accelerator (DAX) clusters are encrypted. The rule is NON_COMPLIANT if a DAX cluster is not encrypted." Emulator: CreateTime 1562803200; Description "Checks that Amazon DynamoDB Accelerator (DAX) clusters are encrypted. The rule is NON_COMPLIANT if a DAX cluster is not encrypted." - the published form opens "Checks if", the emulator opens "Checks that". Fix: seeded catalog record text and CreateTime. Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#197.

Cause 3 of 9: CreateTime for control/n761ztipe2x0pp5mgaid4dnn. AWS: expected 1674432000.0. Emulator: 1597622400. Fix: seeded CreateTime for this catalog record. Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#322.

Cause 4 of 9: CreateTime for control/6qg13kdauc354l7fv9aowjnkk. AWS: expected 1667347200.0. Emulator: 1666656000. Fix: seeded CreateTime for this catalog record. Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#332.

Cause 5 of 9: CreateTime and Description for control/bp9l5hn2iig6rjuabn3xvwkf1 (ElastiCache replication-group encryption in transit). AWS: CreateTime expected 1667347200.0; Description expected "Checks if Amazon ElastiCache replication groups have encryption-in-transit enabled. The rule is NON_COMPLIANT for an ElastiCache replication group if 'TransitEncryptionEnabled' is set to 'false'." Emulator: CreateTime 1658188800; Description ends "... if 'TransitEncryptionEnabled' is disabled." - the published clause names the property value ("is set to 'false'"), the emulator substitutes "is disabled". Fix: seeded catalog record text and CreateTime. Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#333.

Cause 6 of 9: CreateTime and Description for control/5cnql6so7p7bs0khdjodjr9e2 (EMR master node public IP). AWS: CreateTime expected 1638230400.0; Description expected "Detects whether any Amazon Elastic MapReduce (EMR) cluster master nodes have public IP addresses. The rule is NON_COMPLIANT if a master node has a public IP. This guardrail checks clusters that are in RUNNING or WAITING state." Emulator: CreateTime 1579996800; Description "Detects whether any Amazon EMR cluster master nodes have public IP addresses. The rule is NON_COMPLIANT if the master node has a public IP address." - the emulator abbreviates the service name and drops the published sentence scoping the check to RUNNING or WAITING clusters. Fix: seeded catalog record text and CreateTime. Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#359.

Cause 7 of 9: CreateTime for control/6u0kww8esj0lcjf72i3duupeu. AWS: expected 1644451200.0. Emulator: 1540771200. Fix: seeded CreateTime for this catalog record. Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#461.

Cause 8 of 9: CreateTime for control/ld3b6fk2215jn9op0jlk15e2. AWS: expected 1692230400.0. Emulator: 1544745600 - roughly 4.8 years early, the largest skew in the bundle. Fix: seeded CreateTime for this catalog record. Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#497.

Cause 9 of 9: CreateTime for control/b11dsp1kbt9r0e3wbju3sayip. AWS: expected 1637193600.0. Emulator: 1641513600 - here the emulator is LATE, so the skew is not a single constant offset and cannot be corrected globally. Fix: seeded CreateTime for this catalog record. Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#529.

RELATION TO OPEN ISSUES: the replay reports no owner for any of these nine clusters. The open issues 20261206T032641Z-controlcatalog-listcontrols-serves-wrong-createtime-and-reworded-description-for.md, 20261207T221054Z-controlcatalog-listcontrols-serves-unpublished-control-name-createtime-and.md and 20261207T025515Z-controlcatalog-listcontrols-omits-published-config-rule-controls-from.md describe the same family of catalog-fidelity faults but carry other replay keys, so none of them exercises the nine control ARNs above; closing those does not close these.

## Evidence
Fixture controlcatalog-catalog-list-controls-aws-config-configrule, operation ListControls, HTTP 200 expected and 200 observed in all nine clusters - the divergence is entirely in ControlSummary member values keyed by control ARN.

CreateTime (expected -> actual):
- task#149  control/1m3wi9y66gi199vwyqmu4lm4l: 1560384000.0 -> 1653782400
- task#197  control/9msdhdahlvjr0j2jj6kguvzyn: 1594166400.0 -> 1562803200
- task#322  control/n761ztipe2x0pp5mgaid4dnn:  1674432000.0 -> 1597622400
- task#332  control/6qg13kdauc354l7fv9aowjnkk: 1667347200.0 -> 1666656000
- task#333  control/bp9l5hn2iig6rjuabn3xvwkf1: 1667347200.0 -> 1658188800
- task#359  control/5cnql6so7p7bs0khdjodjr9e2: 1638230400.0 -> 1579996800
- task#461  control/6u0kww8esj0lcjf72i3duupeu: 1644451200.0 -> 1540771200
- task#497  control/ld3b6fk2215jn9op0jlk15e2:  1692230400.0 -> 1544745600
- task#529  control/b11dsp1kbt9r0e3wbju3sayip: 1637193600.0 -> 1641513600 (emulator later than AWS)

Description (expected -> actual):
- task#197 control/9msdhdahlvjr0j2jj6kguvzyn:
  expected 'Checks if Amazon DynamoDB Accelerator (DAX) clusters are encrypted. The rule is NON_COMPLIANT if a DAX cluster is not encrypted.'
  actual   'Checks that Amazon DynamoDB Accelerator (DAX) clusters are encrypted. The rule is NON_COMPLIANT if a DAX cluster is not encrypted.'
- task#333 control/bp9l5hn2iig6rjuabn3xvwkf1:
  expected "Checks if Amazon ElastiCache replication groups have encryption-in-transit enabled. The rule is NON_COMPLIANT for an ElastiCache replication group if 'TransitEncryptionEnabled' is set to 'false'."
  actual   "Checks if Amazon ElastiCache replication groups have encryption-in-transit enabled. The rule is NON_COMPLIANT for an ElastiCache replication group if 'TransitEncryptionEnabled' is disabled."
- task#359 control/5cnql6so7p7bs0khdjodjr9e2:
  expected 'Detects whether any Amazon Elastic MapReduce (EMR) cluster master nodes have public IP addresses. The rule is NON_COMPLIANT if a master node has a public IP. This guardrail checks clusters that are in RUNNING or WAITING state.'
  actual   'Detects whether any Amazon EMR cluster master nodes have public IP addresses. The rule is NON_COMPLIANT if the master node has a public IP address.'

Model reference: ControlSummary.CreateTime (Timestamp, 'time when the control was released ... as a governance capability'), ControlSummary.Description (@required String, 'A description of the control, as it may appear in the console'), keyed by ControlSummary.Arn - services/service-com-amazonaws-controlcatalog-controlcatalog/smithy-model/com-amazonaws-controlcatalog-controlcatalog.json.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture controlcatalog-catalog-list-controls-aws-config-configrule from trace set simparity-wire-aws-v1.
3. Inspect the representative step task#149: ListControls answers 200, and $.Controls[Arn="arn:aws:controlcatalog:::control/1m3wi9y66gi199vwyqmu4lm4l"].CreateTime is 1653782400 where the recording has 1560384000.0.
4. Repeat for steps task#197, task#322, task#332, task#333, task#359, task#461, task#497 and task#529 of the same fixture and compare, per control ARN, ControlSummary.CreateTime and (for task#197, task#333, task#359) ControlSummary.Description against the recorded response.
5. Equivalently, call ListControls against the emulator with the Implementation filter for Type AWS::Config::ConfigRule and compare each returned ControlSummary's CreateTime/Description with AWS's published catalog record for the same control ARN.
