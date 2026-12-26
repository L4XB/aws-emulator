Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-common-controls
Issue-Step: task#33
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-common-controls
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/3qh8ua1f3crgbqq5o5oacp183"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/3qh8ua1f3crgbqq5o5oacp183"].Name
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/4szpn1bel7rlb23itzc3twr04"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/4szpn1bel7rlb23itzc3twr04"].Name
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/54f38wcns10dy8fgjoqvr4qhq"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/54f38wcns10dy8fgjoqvr4qhq"].Name
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/78507vps26hk5pt0o5ognwi0g"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/78507vps26hk5pt0o5ognwi0g"].Name
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/9ch3lky4z93wpq0nr30mlp0do"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/9ch3lky4z93wpq0nr30mlp0do"].Name
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/ae752lw2nxmap2m7cr6j3pygu"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/ae752lw2nxmap2m7cr6j3pygu"].Name
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2bszf09njsuc63yca8q0adybi"].Description
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2bszf09njsuc63yca8q0adybi"].Name
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: 10b3e0d88dd0ad2e7fcfc37d365eb449b96d7618

# ListCommonControls serves paraphrased and mismatched common-control Name and Description

> _Note: this issue was identified against the code base at commit `10b3e0d88dd0ad2e7fcfc37d365eb449b96d7618`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCommonControls

## Description
ControlCatalog's ListCommonControls does return entries for some objective filters, but the entries it returns carry the WRONG Name and Description for the common-control ARN they are keyed by: the text is either a shortened paraphrase of the catalogue text (first sentence only, trailing requirements dropped) or belongs to an entirely different common control than the one the Arn names. The Arn is correct and matches, so the defect is purely in the seeded Name/Description payload attached to each ARN — the record identity is right and its content is wrong. This is distinct from the already-open issue 20261030T021409Z-controlcatalog-listcommoncontrols-returns-an-empty-commoncontrols-list-for-every--r2.md, which covers filters for which the emulator serves an EMPTY CommonControls list; that issue does not cover the clusters below, where the list is non-empty and the per-record text diverges (the replay reports these three clusters as unowned). THREE causes are bundled here and ALL THREE must be closed and re-replayed before this issue is done.

AWS (shared by all three causes): Smithy ListCommonControls (POST /common-controls; paginated MaxResults/NextToken, items CommonControls). Each CommonControlSummary has @required Arn (CommonControlArn, @length 41..2048, pattern ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$), Name, Description, Domain, Objective, CreateTime, LastUpdateTime. Name is documented as "The name of the common control" and Description as "The description of the common control": for a given common-control ARN AWS returns that control's full catalogue name and its complete catalogue description text, identical on every call and identical to what GetControl/the catalogue publishes for that ARN. The recordings are 200 successes; no error is involved.

Emulator (shared by all three causes): status matches (200) and the Arn set matches, but $.CommonControls[Arn="..."].Name and .Description come back with different text for the matched ARNs — in some records a truncated form of the real description (the first clause, with the remaining requirements removed), in others the name and description of a different control concept altogether, i.e. the seeded text rows are misaligned against the ARN they are attached to.

Why: a client that enumerates common controls to render the catalogue taxonomy, to map a framework requirement onto AWS common controls, or to display the control text to an auditor, receives authoritative-looking text that is not the control's text. Because the Arn is correct, nothing signals the mismatch: the client caches and displays wrong control names and abbreviated descriptions, and any text-matching or compliance-mapping logic keyed on Name silently fails to match AWS.

Fix: the common-control seed data read by the ListCommonControls handler in services/service-com-amazonaws-controlcatalog-controlcatalog, plus the projection that builds each CommonControlSummary — each ARN's row must carry that control's full, unabridged catalogue Name and Description, and the rows must not be shifted relative to their ARNs.

Cause 1 of 3: fixture controlcatalog-catalog-list-common-controls, step task#33 — for common-control/3qh8ua1f3crgbqq5o5oacp183 the emulator serves Name 'Access control systems management' and a one-sentence Description, where AWS serves Name 'Access control policies and permissions management' and the full description (centralized access control systems ... deny-all by default ... least privilege enforced). For common-control/4szpn1bel7rlb23itzc3twr04 the emulator serves the text of a different control entirely (Name 'Privileged access approval', 'Approve, time-bound and record every grant of privileged access.') where AWS serves Name 'System-level account interactive logon' and its interactive-login policy description.

Cause 2 of 3: fixture controlcatalog-catalog-list-common-controls, step task#49 — four ARNs in the same response carry other controls' text: common-control/9ch3lky4z93wpq0nr30mlp0do is served as 'Require multi-factor authentication' instead of 'Multi-factor authentication (MFA)'; common-control/78507vps26hk5pt0o5ognwi0g is served as 'Session timeout enforcement' instead of 'Secrets generation and vaulting'; common-control/54f38wcns10dy8fgjoqvr4qhq is served as 'Failed authentication lockout' instead of 'Access control segmentation'; common-control/ae752lw2nxmap2m7cr6j3pygu likewise diverges on Name and Description. Each Description diverges with the Name, confirming whole rows are misassigned rather than individual fields being truncated.

Cause 3 of 3: fixture controlcatalog-catalog-list-common-controls, step task#53 — common-control/2bszf09njsuc63yca8q0adybi is served with Name 'Incident root cause analysis' and a Description truncated after the first sentence, where AWS serves Name 'Root cause analysis and interviews' and the full text ("... Document all analysis and root cause findings and make available to relevant teams.").

Traces: controlcatalog-catalog-list-common-controls#task#33, #task#49, #task#53 (the three cluster representatives; one recorded step each).

## Evidence
Replay of simparity-wire-aws-v1, operation ListCommonControls (POST /common-controls), verdict mismatch on three clusters, each expected_status 200 / actual_status 200, divergence_key service=controlcatalog|ListCommonControls|status=200->200|keys=$.CommonControls[Arn="..."].Description,$.CommonControls[Arn="..."].Name.

Cause 1 (task#33):
$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/3qh8ua1f3crgbqq5o5oacp183"].Name: value_mismatch (expected 'Access control policies and permissions management', got 'Access control systems management')
$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/3qh8ua1f3crgbqq5o5oacp183"].Description: value_mismatch (expected 'Implement and manage centralized access control systems for managing user and system-level access policies and permissions to infrastructure, systems, applications, and data. Configure settings, behaviors, and privileges for users and computers, including remote user access settings and user account lockout policies based on an organization defined number of failed logon attempts. Permissions should be set to deny-all by default unless explicitly allowed ensuring least privilege is enforced. Document, implement and enforce strong user and system-level access and entitlement policies using technical automations and workflows where feasible.', got 'Implement and manage centralized access control systems for managing user and system-level access policies and permissions to infrastructure, systems, applications, and data.')
$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/4szpn1bel7rlb23itzc3twr04"].Name: value_mismatch (expected 'System-level account interactive logon', got 'Privileged access approval')
$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/4szpn1bel7rlb23itzc3twr04"].Description: value_mismatch (expected 'Implement policies allowing interactive login for system and application accounts only by exception with business justification. Enforce limited usage times, user attribution controls, and management approval. Prevent hard-coded passwords or secrets in code, scripts, and configurations.', got 'Approve, time-bound and record every grant of privileged access.')

Cause 2 (task#49):
$.CommonControls[Arn=".../9ch3lky4z93wpq0nr30mlp0do"].Name: value_mismatch (expected 'Multi-factor authentication (MFA)', got 'Require multi-factor authentication'); .Description: value_mismatch (expected 'Require multi-factor authentication for user identity verification using multiple evidence types: something they know (password), have (token/smartcard), or are (biometrics). Use to layer defense between networks, systems, or applications.', got 'Require multi-factor authentication for access to systems, applications, and data.')
$.CommonControls[Arn=".../78507vps26hk5pt0o5ognwi0g"].Name: value_mismatch (expected 'Secrets generation and vaulting', got 'Session timeout enforcement'); .Description: value_mismatch (expected 'Define and implement unique password and secret generation processes, and implement vaulting mechanisms for secure storage and retrieval.', got 'End an authenticated session after a period of inactivity or a maximum lifetime.')
$.CommonControls[Arn=".../54f38wcns10dy8fgjoqvr4qhq"].Name: value_mismatch (expected 'Access control segmentation', got 'Failed authentication lockout'); .Description: value_mismatch (expected 'Restrict access to data and resources by applying identity and access management controls to further segment environments based on user identity, device type, or other identity and authentication criteria.', got 'Lock or throttle an identity after repeated failed authentication attempts.')
$.CommonControls[Arn=".../ae752lw2nxmap2m7cr6j3pygu"].Name and .Description: value_mismatch (expected the secure session-management control text, got other text)

Cause 3 (task#53):
$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2bszf09njsuc63yca8q0adybi"].Name: value_mismatch (expected 'Root cause analysis and interviews', got 'Incident root cause analysis')
$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/2bszf09njsuc63yca8q0adybi"].Description: value_mismatch (expected 'Conduct and document stakeholder interviews and analyze relevant evidence to identify and understand security incident root causes. Document all analysis and root cause findings and make available to relevant teams.', got 'Conduct and document stakeholder interviews and analyze relevant evidence to identify and understand security incident root causes.')

In all three clusters the reports are keyed by Arn (not by index) and contain only Name/Description value_mismatch entries — the ARNs themselves match, so the response shape and the record identities are correct and only the text payload diverges. Stated generally: AWS -> 200 with every CommonControlSummary carrying that ARN's own full catalogue Name and Description; emulator -> 200 with truncated or cross-assigned Name/Description for the same ARNs. The ARNs quoted above are the identifiers the recordings exercise; the requirement is that whatever ARN is served carries its own unabridged catalogue text.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture controlcatalog-catalog-list-common-controls step task#33 (representative): POST /common-controls with that step's CommonControlFilter -> the emulator answers 200 with the right ARNs but serves 'Access control systems management' / a one-sentence description for common-control/3qh8ua1f3crgbqq5o5oacp183, and another control's name and text for common-control/4szpn1bel7rlb23itzc3twr04.
3. Replay step task#49 of the same fixture -> four ARNs (9ch3lky4z93wpq0nr30mlp0do, 78507vps26hk5pt0o5ognwi0g, 54f38wcns10dy8fgjoqvr4qhq, ae752lw2nxmap2m7cr6j3pygu) come back with other controls' Name and Description.
4. Replay step task#53 of the same fixture -> common-control/2bszf09njsuc63yca8q0adybi comes back with a different Name and a Description truncated after its first sentence.
5. Confirm the fix by re-replaying all three steps (task#33, task#49, task#53): each CommonControlSummary must carry the full, unabridged catalogue Name and Description belonging to its own Arn, with no row shifted onto a neighbouring ARN.
