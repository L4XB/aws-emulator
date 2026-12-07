Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-controls-aws-config-configrule
Issue-Step: task#210
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-controls-aws-config-configrule
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/dekrrxbiux86m6jdowdsbamze"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/dekrrxbiux86m6jdowdsbamze"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/8c3i4catfgmyy1e19476v06rr"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/8c3i4catfgmyy1e19476v06rr"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/dapfipucxch2ujdmluzeiunbb"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/dapfipucxch2ujdmluzeiunbb"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/dapfipucxch2ujdmluzeiunbb"].Name
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/bi738zni6ovf9d6dagobqtk6g"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/bi738zni6ovf9d6dagobqtk6g"].GovernedResources[*]
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/1y2qzm1bd1pnickalkqh0613s"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/1y2qzm1bd1pnickalkqh0613s"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/1y2qzm1bd1pnickalkqh0613s"].Name
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/4kbh6euysu0ufxhdzh76kq6rd"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/4kbh6euysu0ufxhdzh76kq6rd"].Name
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/cyhjhc3mpovjzguuvlzsneso3"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/cyhjhc3mpovjzguuvlzsneso3"].Name
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/1klk5z4sby5l0cfx65dmq2dsk"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/1klk5z4sby5l0cfx65dmq2dsk"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/1klk5z4sby5l0cfx65dmq2dsk"].Name
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/dfanrd8y5p7oj8fjyugqnakfr"].CreateTime
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/dfanrd8y5p7oj8fjyugqnakfr"].Description
Issue-Key: controlcatalog|ListControls|2xx->2xx|$.Controls[Arn="arn:aws:controlcatalog:::control/50z1ot237wl8u1lv5ufau6qqo"].Description
Issue-Commit: 416227b247223a884a35613073be6f81f1f65271

# controlcatalog ListControls serves unpublished control Name, CreateTime and GovernedResources

> _Note: this issue was identified against the code base at commit `416227b247223a884a35613073be6f81f1f65271`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListControls

## Description
This issue bundles 10 causes with ONE shared fault: for controls that the emulator DOES return under the correct catalog-assigned ARN, the per-control metadata attached to the `ControlSummary` is not the published metadata. Three members diverge, independently of each other: `Name` is a paraphrase of the published display name, `Description` is a paraphrase of the published description, and `CreateTime` is an unrelated timestamp. One cause additionally shows `GovernedResources` served in a different order from the published list. All ten are 200 -> 200 mismatches on `$.Controls[Arn=...]`, so status, envelope and ARN are right and only the record contents diverge; all ten are on fixture `controlcatalog-catalog-list-controls-aws-config-configrule` (the AWS Config managed-rule slice), which points at one shared seed table.

AWS: Smithy `ListControls` -> POST /list-controls, output `Controls` REQUIRED (list of ControlSummary). `ControlSummary.Name` is required, "The display name of the control". `ControlSummary.Description` is required, "A description of the control, as it may appear in the console. Describes the functionality of the control." `ControlSummary.CreateTime` is a Timestamp, "A timestamp that notes the time when the control was released (start of its life) as a governance capability in Amazon Web Services." `ControlSummary.GovernedResources` is a list, "A list of resource types that are governed by this control ... For Amazon Web Services controls, the resources are represented as CloudFormation resource types." All four are stable catalog-published facts for a given control ARN, never per-run values: there are no request- or state-derived variable parts in a control's Name, Description or release timestamp, so ANY wording or value difference is a defect. The exact published strings and timestamps are recorded behavior only (the model does not enumerate catalog content); the recorded response is the requirement.
Emulator: HTTP 200 with the right ARN but reworded Name/Description text, a CreateTime that differs by months or years, and in one case GovernedResources permuted.
Why: a client that keys a compliance inventory on control release date computes the wrong control age and the wrong "new since" set; a client that diffs the published Name/Description against its own copy of the catalog sees a spurious change on every poll and may re-publish wrong control text to auditors; a client that selects controls by governed resource type and relies on list position mis-targets resources.
Fix: the ListControls seed/state table for the Config managed-rule control set — the Name, Description, CreateTime and GovernedResources columns of the affected rows — not the serializer, since the surrounding record and envelope serialize correctly.
Traces: the 10 fixture steps named per cause below.

Cause 1 of 10: control `arn:aws:controlcatalog:::control/dekrrxbiux86m6jdowdsbamze` (DMS replication instance not public).
  AWS: recorded response gives CreateTime 1638230400.0 and Description 'Detects whether AWS Database Migration Service replication instances are public. The rule is NON_COMPLIANT if the value of the PubliclyAccessible field is set as True.'
  Emulator: CreateTime 1585008000; Description 'Detects whether replication instances for AWS Database Migration Service are public. The rule is NON_COMPLIANT if the PubliclyAccessible field is set to true.' (clause reordered, "the value of ... is set as True" rewritten to "... is set to true").
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#210.

Cause 2 of 10: control `arn:aws:controlcatalog:::control/8c3i4catfgmyy1e19476v06rr` (EBS volume not persisting independently of its instance).
  AWS: recorded response gives CreateTime 1564444800.0 and Description 'Do not allow an Amazon EBS volume, a durable, block-level storage device that you can attach to a single EC2 instance, to persist independently from the running life of an EC2 instance.'
  Emulator: CreateTime 1658102400; Description 'Reduce unnecessary cost by disallowing Amazon EBS volumes that are unattached to an EC2 instance.' This is the worst of the ten: the published description's subject (persistence independent of the instance life) is replaced with a different rationale (cost of unattached volumes), so the emulator states a different control semantics.
  Why / Fix: as above; a client reading this description to decide what the control enforces is actively misinformed.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#283.

Cause 3 of 10: control `arn:aws:controlcatalog:::control/dapfipucxch2ujdmluzeiunbb` (GuardDuty non-archived findings).
  AWS: recorded response gives CreateTime 1575936000.0, Name 'Checks if Amazon GuardDuty has findings that are non-archived' and Description 'Checks if Amazon GuardDuty has findings that are non-archived. The rule is NON_COMPLIANT if GuardDuty has non-archived low/medium/high severity findings older than the specified number in the daysLowSev/daysMediumSev/daysHighSev parameter.'
  Emulator: CreateTime 1669334400; Name 'Checks whether Amazon GuardDuty has findings that are non-archived'; Description 'Checks whether Amazon GuardDuty has findings that are non-archived. The rule is NON_COMPLIANT if Amazon GuardDuty has non-archived low, medium or high severity findings older than the specified number in the daysLowSev, daysMediumSev or daysHighSev parameter.' ("Checks if" rewritten to "Checks whether"; the slash-joined severity and parameter lists expanded to comma lists).
  Why / Fix: as above; this cause shows Name diverges too, not only Description.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#398.

Cause 4 of 10: control `arn:aws:controlcatalog:::control/bi738zni6ovf9d6dagobqtk6g` (IAM principal control).
  AWS: recorded response gives CreateTime 1594166400.0 and GovernedResources with 'AWS::IAM::Group' at index 0 and 'AWS::IAM::User' at index 2.
  Emulator: CreateTime 1651276800; GovernedResources with 'AWS::IAM::User' at index 0 and 'AWS::IAM::Group' at index 2 — the same resource types in a different order.
  Why: a client that reads GovernedResources positionally, or that diffs the list as an ordered sequence, sees a change that did not happen. Fix: the GovernedResources column of this seed row must preserve the published order.
  Fix: as above, GovernedResources and CreateTime columns.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#405.

Cause 5 of 10: control `arn:aws:controlcatalog:::control/1y2qzm1bd1pnickalkqh0613s` (IAM policy no full access).
  AWS: recorded response gives CreateTime 1594771200.0, Name 'Checks if AWS Identity and Access Management (IAM) policies grant permissions to all actions on individual AWS resources' and the matching Description ending '... The rule is NON_COMPLIANT if the managed IAM policy allows full access to at least 1 AWS service.'
  Emulator: CreateTime 1679443200; Name 'Checks if AWS Identity and Access Management (IAM) policies that you create have Allow statements that grant permissions to all actions on individual AWS resources'; Description '... The rule is NON_COMPLIANT if the created customer managed IAM policy allows full access to at least 1 AWS service.' (the emulator narrows "managed IAM policy" to "created customer managed IAM policy").
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#410.

Cause 6 of 10: control `arn:aws:controlcatalog:::control/4kbh6euysu0ufxhdzh76kq6rd` (KMS key not scheduled for deletion).
  AWS: recorded response gives Name 'Checks if AWS Key Management Service (AWS KMS) keys are not scheduled for deletion in AWS KMS' and Description 'Checks if AWS Key Management Service (AWS KMS) keys are not scheduled for deletion in AWS KMS. The rule is NON_COMPLIANT if KMS keys are scheduled for deletion.'
  Emulator: Name 'Checks if AWS KMS keys are not scheduled for deletion in AWS Key Management Service (AWS KMS)'; Description likewise — the expansion and the short form are swapped between the two halves of the sentence. CreateTime matches on this row.
  Why / Fix: as above; this cause proves the columns are independently wrong — a fix that only corrects CreateTime leaves it failing.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#462.

Cause 7 of 10: control `arn:aws:controlcatalog:::control/cyhjhc3mpovjzguuvlzsneso3` (Secrets Manager secret accessed recently).
  AWS: recorded response gives Name 'Checks if AWS Secrets Manager secrets have been accessed in the past 90 days' and Description 'Checks if AWS Secrets Manager secrets have been accessed in the past 90 days. This rule is NON_COMPLIANT if a secret has not been accessed in 90 days.'
  Emulator: Name 'Checks if AWS Secrets Manager secrets have been accessed within 90 days'; Description '... within 90 days. The rule is NON_COMPLIANT if a secret has not been accessed in 90 days.' ("in the past 90 days" -> "within 90 days", "This rule" -> "The rule"). CreateTime matches.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#668.

Cause 8 of 10: control `arn:aws:controlcatalog:::control/1klk5z4sby5l0cfx65dmq2dsk` (Security Hub enabled).
  AWS: recorded response gives CreateTime 1590364800.0, Name 'Checks if AWS Security Hub is enabled for an AWS Account' and Description 'Checks if AWS Security Hub is enabled for an AWS Account. The rule is NON_COMPLIANT if AWS Security Hub is not enabled.'
  Emulator: CreateTime 1577491200; Name and Description with 'an AWS account' in place of the published 'an AWS Account'.
  Why / Fix: as above. Even a case-only difference is a defect here, because the whole string is fixed published text with no variable part.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#670.

Cause 9 of 10: control `arn:aws:controlcatalog:::control/dfanrd8y5p7oj8fjyugqnakfr` (SSM documents not public).
  AWS: recorded response gives CreateTime 1638230400.0 and Description "Detects whether AWS Systems Manager (SSM) documents owned by the account are public. This rule is NON_COMPLIANT if any documents with owner 'Self' are public."
  Emulator: CreateTime 1657324800; Description "Detects whether AWS Systems Manager documents owned by the account are public. The rule is NON_COMPLIANT if Systems Manager documents with the owner 'Self' are public." (the '(SSM)' expansion dropped, 'This rule' -> 'The rule', 'any documents with owner' -> 'documents with the owner').
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#687.

Cause 10 of 10: control `arn:aws:controlcatalog:::control/50z1ot237wl8u1lv5ufau6qqo` (VPC subnet no public IP).
  AWS: recorded response gives Description 'Detects whether Amazon Virtual Private Cloud (Amazon VPC) subnets are assigned a public IP address. The rule is COMPLIANT if Amazon VPC does not have subnets that are assigned a public IP address. The rule is NON_COMPLIANT if Amazon VPC has subnets that are assigned a public IP address.'
  Emulator: 'Detects whether any Amazon VPC subnets are assigned a public IP address. The rule is COMPLIANT if Amazon VPC subnets do not have a public IP address assigned. The rule is NON_COMPLIANT if Amazon VPC has subnets that are assigned a public IP address.' (the 'Amazon Virtual Private Cloud (Amazon VPC)' expansion dropped and the COMPLIANT sentence rewritten). CreateTime and Name match, so this row's sole defect is Description.
  Why / Fix: as above.
  Traces: controlcatalog-catalog-list-controls-aws-config-configrule#task#694.

Relation to open issues: five ListControls issues are already open on this service — "ListControls serves wrong CreateTime and reworded Description for published Config controls", "controlcatalog ListControls reports wrong Severity and synthetic ARNs for published Config controls", "controlcatalog ListControls fabricates hex control identifiers instead of catalog-assigned ARNs" and "controlcatalog ListControls omits published Config-rule controls from the implementation-filtered page". The replay reported all 10 clusters above as unowned: the CreateTime/Description issue carries a different set of replay keys (task#531, task#547, task#574, task#619, task#630, task#662, task#714, task#717) and names no Name or GovernedResources defect, and the other issues are about the ARN a record is served under, its Severity, or the record being absent entirely. Closing any of those does not close these ten rows.

## Evidence
All 10 clusters are verdict=mismatch with expected_status 200 and actual_status 200, affected_count 1 each; only `$.Controls[Arn=...]` member values diverge.

1. task#210 $.Controls[Arn=".../dekrrxbiux86m6jdowdsbamze"].CreateTime: expected 1638230400.0, got 1585008000; .Description: expected 'Detects whether AWS Database Migration Service replication instances are public. The rule is NON_COMPLIANT if the value of the PubliclyAccessible field is set as True.', got 'Detects whether replication instances for AWS Database Migration Service are public. The rule is NON_COMPLIANT if the PubliclyAccessible field is set to true.'
2. task#283 $.Controls[Arn=".../8c3i4catfgmyy1e19476v06rr"].CreateTime: expected 1564444800.0, got 1658102400; .Description: expected 'Do not allow an Amazon EBS volume, a durable, block-level storage device that you can attach to a single EC2 instance, to persist independently from the running life of an EC2 instance.', got 'Reduce unnecessary cost by disallowing Amazon EBS volumes that are unattached to an EC2 instance.'
3. task#398 $.Controls[Arn=".../dapfipucxch2ujdmluzeiunbb"].CreateTime: expected 1575936000.0, got 1669334400; .Name: expected 'Checks if Amazon GuardDuty has findings that are non-archived', got 'Checks whether Amazon GuardDuty has findings that are non-archived'; .Description: expected '... The rule is NON_COMPLIANT if GuardDuty has non-archived low/medium/high severity findings older than the specified number in the daysLowSev/daysMediumSev/daysHighSev parameter.', got '... The rule is NON_COMPLIANT if Amazon GuardDuty has non-archived low, medium or high severity findings older than the specified number in the daysLowSev, daysMediumSev or daysHighSev parameter.'
4. task#405 $.Controls[Arn=".../bi738zni6ovf9d6dagobqtk6g"].CreateTime: expected 1594166400.0, got 1651276800; .GovernedResources[0]: expected 'AWS::IAM::Group', got 'AWS::IAM::User'; .GovernedResources[2]: expected 'AWS::IAM::User', got 'AWS::IAM::Group'.
5. task#410 $.Controls[Arn=".../1y2qzm1bd1pnickalkqh0613s"].CreateTime: expected 1594771200.0, got 1679443200; .Name and .Description reworded as described in Cause 5.
6. task#462 $.Controls[Arn=".../4kbh6euysu0ufxhdzh76kq6rd"].Name: expected 'Checks if AWS Key Management Service (AWS KMS) keys are not scheduled for deletion in AWS KMS', got 'Checks if AWS KMS keys are not scheduled for deletion in AWS Key Management Service (AWS KMS)'; .Description likewise (sole divergent keys — CreateTime matches).
7. task#668 $.Controls[Arn=".../cyhjhc3mpovjzguuvlzsneso3"].Name: expected 'Checks if AWS Secrets Manager secrets have been accessed in the past 90 days', got 'Checks if AWS Secrets Manager secrets have been accessed within 90 days'; .Description: expected '... This rule is NON_COMPLIANT if a secret has not been accessed in 90 days.', got '... The rule is NON_COMPLIANT if a secret has not been accessed in 90 days.'
8. task#670 $.Controls[Arn=".../1klk5z4sby5l0cfx65dmq2dsk"].CreateTime: expected 1590364800.0, got 1577491200; .Name: expected 'Checks if AWS Security Hub is enabled for an AWS Account', got '... an AWS account'; .Description likewise.
9. task#687 $.Controls[Arn=".../dfanrd8y5p7oj8fjyugqnakfr"].CreateTime: expected 1638230400.0, got 1657324800; .Description: expected "Detects whether AWS Systems Manager (SSM) documents owned by the account are public. This rule is NON_COMPLIANT if any documents with owner 'Self' are public.", got "Detects whether AWS Systems Manager documents owned by the account are public. The rule is NON_COMPLIANT if Systems Manager documents with the owner 'Self' are public."
10. task#694 $.Controls[Arn=".../50z1ot237wl8u1lv5ufau6qqo"].Description: expected 'Detects whether Amazon Virtual Private Cloud (Amazon VPC) subnets are assigned a public IP address. The rule is COMPLIANT if Amazon VPC does not have subnets that are assigned a public IP address. ...', got 'Detects whether any Amazon VPC subnets are assigned a public IP address. The rule is COMPLIANT if Amazon VPC subnets do not have a public IP address assigned. ...' (sole divergent key).

Model citation: smithy_query operation=ListControls -> POST /list-controls, http code 200, output `Controls` required list, paginated {NextToken, MaxResults range 1..100, items Controls}, errors AccessDeniedException 403 / InternalServerException 500 / ThrottlingException 429 / ValidationException 400. smithy_query shape=ControlSummary -> `Arn` required (pattern ^arn:(aws(?:[-a-z]*)?):(controlcatalog|controltower):[a-zA-Z0-9-]*::control/[0-9a-zA-Z_\-]+$), `Name` required "The display name of the control", `Description` required "A description of the control, as it may appear in the console", `CreateTime` Timestamp "the time when the control was released (start of its life) as a governance capability", `GovernedResources` list "resource types that are governed by this control ... represented as CloudFormation resource types".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the bound wire corpus (trace set simparity-wire-aws-v1) with replay_wire_corpus().
2. Fixture `controlcatalog-catalog-list-controls-aws-config-configrule` drives POST /list-controls (controlcatalog ListControls) across the AWS Config managed-rule slice of the catalog.
3. For the representative, run step `task#210`: locate the returned `$.Controls` element whose `Arn` is `arn:aws:controlcatalog:::control/dekrrxbiux86m6jdowdsbamze` and compare `CreateTime` and `Description` with the recorded response. CreateTime comes back 1585008000 instead of 1638230400, and the published sentence 'the value of the PubliclyAccessible field is set as True' is served as 'the PubliclyAccessible field is set to true'.
4. Repeat for steps task#283, task#398, task#405, task#410, task#462, task#668, task#670, task#687 and task#694 of the same fixture, matching each returned control by its `Arn` as listed in the evidence. task#462, task#668 and task#694 diverge without any CreateTime error; task#405 diverges on GovernedResources order; the rest diverge on CreateTime plus Name and/or Description.
5. Every step returns HTTP 200 with a well-formed ListControlsResponse, so the divergence is only visible by comparing member values of the matched `$.Controls` element — not by status.
