Issue-Source: trace-sweep-divergence
Issue-Trace: controlcatalog-catalog-list-common-controls
Issue-Step: task#49
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-common-controls
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog
Issue-Key: controlcatalog|ListCommonControls|2xx->2xx|$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/ae752lw2nxmap2m7cr6j3pygu"].Description
Issue-Finder-Service: com.amazonaws.controlcatalog#ControlCatalog
Issue-Trace-Services: com.amazonaws.controlcatalog#ControlCatalog
Issue-Commit: ece91269dcdb48e524cddbdbbe191ea30a1d1824

# ListCommonControls serves a rewritten Description for the session-management common control

> _Note: this issue was identified against the code base at commit `ece91269dcdb48e524cddbdbbe191ea30a1d1824`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCommonControls

## Description
Cause 1 of 1: ListCommonControls returns a CommonControlSummary whose required Description member carries text the emulator authored instead of the catalog text AWS publishes for that common control.

AWS: Smithy: ControlCatalog ListCommonControls -> ListCommonControlsResponse.CommonControls : CommonControlSummaryList of CommonControlSummary; CommonControlSummary.Description is @required (target String, doc "The description of the common control."). The ControlCatalog common-control catalog is a read-only AWS-curated catalog (ListCommonControls is @readonly, HTTP POST /common-controls, 200), so for a given common-control ARN the Arn/Name/Description/Domain/Objective triple is fixed catalog content, not per-account or per-run state; the model constrains Arn to ^arn:(aws(?:[-a-z]*)?):controlcatalog:::common-control/[0-9a-z]+$. The model does not enumerate the description strings themselves, so the exact text is recorded behavior only: the recording shows the entry whose Arn ends in common-control/ae752lw2nxmap2m7cr6j3pygu described as session-management guidance phrased around how long a session may remain active and how often users must re-authenticate.

Emulator: the same ARN is returned with a different Description string - the emulator substitutes its own paraphrase about terminating a session after a defined period of inactivity or at a maximum session lifetime and re-authenticating before a session is resumed. Status is 200 and every other member of that summary matches, so the defect is purely the Description value for this catalog row; the response is otherwise well formed.

Why: clients treat the common-control catalog as authoritative reference data. A caller that renders the description into a compliance report, diffs the catalog between runs to detect AWS catalog updates, or keys/matches control guidance on description text gets content that exists nowhere in AWS, and a diff against the real catalog reports a spurious change on this row. Because Description is @required and always populated, there is no signal to the client that the text is synthesized.

Fix: the controlcatalog common-control catalog data that ListCommonControls serializes - the seeded CommonControlSummary row for the session-management common control must carry the catalog's published Description verbatim rather than a locally written paraphrase; the ListCommonControls handler itself should pass catalog text through unmodified.

Traces: controlcatalog-catalog-list-common-controls#task#49 (ListCommonControls, expected 200 / got 200, $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/ae752lw2nxmap2m7cr6j3pygu"].Description value_mismatch).

Related but NOT covering this: open issue 20261030T021409Z-controlcatalog-listcommoncontrols-returns-an-empty-commoncontrols-list-for-every--r2.md covers ListCommonControls returning an EMPTY CommonControls list for objective filters (this step returns a populated list), and open issue 20261220T134920Z-controlcatalog-list-apis-serve-a-catalog-with-published.md covers the ListControls/ListObjectives catalog rows. Neither carries this step's replay key, so this divergence is filed net-new.

## Evidence
Fixture controlcatalog-catalog-list-common-controls, step task#49, ListCommonControls.
Expected status 200, actual status 200 (status matches).
Diverging field: $.CommonControls[Arn="arn:aws:controlcatalog:::common-control/ae752lw2nxmap2m7cr6j3pygu"].Description
  expected: 'Manage user sessions securely, including the length of time a session can remain active, and how often users must re-authenticate.'
  actual:   'Define and implement secure session management processes, including terminating a session after a defined period of inactivity or at a maximum session lifetime, and re-authenticating before a session is resumed.'
Fixed vs variable parts: the Description string is fixed AWS catalog content for the common-control ARN that selects the row; the ARN itself is the variable identifier taken from the catalog (here arn:aws:controlcatalog:::common-control/ae752lw2nxmap2m7cr6j3pygu). All other members of this summary (Arn, Name, Domain, Objective, CreateTime, LastUpdateTime) matched.
Model citation: CommonControlSummary.Description is @required String; ListCommonControls is @readonly, POST /common-controls, 200, output CommonControls @required.
Divergence key: service=controlcatalog|ListCommonControls|status=200->200|keys=$.CommonControls[Arn="arn:aws:controlcatalog:::common-control/ae752lw2nxmap2m7cr6j3pygu"].Description
Cluster size: 1 affected step (controlcatalog-catalog-list-common-controls#task#49); stub_path empty, owned_by empty.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire fixture corpus simparity-wire-aws-v1.
2. Replay fixture controlcatalog-catalog-list-common-controls, step task#49: POST /common-controls (ListCommonControls) with that step's recorded CommonControlFilter/MaxResults body.
3. In the 200 response, locate the element of $.CommonControls whose Arn is arn:aws:controlcatalog:::common-control/ae752lw2nxmap2m7cr6j3pygu.
4. Compare its Description to the recorded one: the emulator returns its own paraphrase of session management instead of the catalog's published description, while Arn, Name, Domain, Objective, CreateTime and LastUpdateTime all match.
