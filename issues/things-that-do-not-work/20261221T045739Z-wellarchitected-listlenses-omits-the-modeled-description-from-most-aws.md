Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-catalog-list-lenses
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-catalog-list-lenses
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|ListLenses|2xx->2xx|$.LensSummaries[*]
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: e180db0f6c983ad3cb56e8817ee578318d3c838a

# ListLenses omits the modeled Description from most AWS-official lens summaries

> _Note: this issue was identified against the code base at commit `e180db0f6c983ad3cb56e8817ee578318d3c838a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLenses

## Description
Cause 1 of 1: ListLenses serves AWS-official lens summaries whose modeled `Description` member is absent, for every official lens past the first few entries of the emulator's catalog.

AWS: `ListLenses` returns `LensSummaries`, a list of `LensSummary`. Smithy: `LensSummary` declares the member `Description` -> `LensDescription` with `@length(min: 1, max: 1024)` (`com.amazonaws.wellarchitected#LensSummary`, members LensArn, LensAlias, LensName, LensType, Description, CreatedAt, UpdatedAt, LensVersion, Owner, LensStatus). For every AWS-official lens AWS publishes, the summary carries that lens's catalog description text — the recorded response carries a non-empty `Description` on each of the sixteen AWS_OFFICIAL summaries, e.g. the Government Lens summary (`arn:aws:wellarchitected::aws:lens/government`, LensVersion 2024-03-26, LensType AWS_OFFICIAL, LensStatus PUBLISHED) carries the government-lens description paragraph, and the Healthcare Industry Lens summary (`arn:aws:wellarchitected::aws:lens/healthcare`) carries "Best practices and guidance for how to design, deploy, and manage your healthcare workloads in the AWS Cloud." The requirement is structural, not textual-per-run: every AWS_OFFICIAL summary the emulator publishes content for must carry the `Description` of that lens from the same catalog every other lens operation reads its content from; only the text is per-lens data drawn from that catalog.

Emulator: status 200 and the list is otherwise right — the same lenses, in the same order, each with the correct `LensArn`, `LensName`, `LensType`, `LensVersion`, `Owner`, `LensStatus`, `CreatedAt` and `UpdatedAt` — but the summaries at `$.LensSummaries[7]` through `$.LensSummaries[15]` carry NO `Description` member at all. Replay reports those nine indices as `missing`, e.g. `$.LensSummaries[7]: missing (expected {'LensName': 'Government Lens', ..., 'Description': 'The Government Lens helps people understand the special context and requirements of government ...'}, got {'LensArn': 'arn:aws:wellarchitected::aws:lens/government', 'LensAlias': 'government', 'LensName': 'Government Lens', 'LensType': 'AWS_OFFICIAL', 'CreatedAt': 1711045854, 'UpdatedAt': 1711045854, 'LensVersion': '2024-03-26', 'Owner': 'AWS', 'LensStatus': 'PUBLISHED'})`, and the same for `[8]` (healthcare), `[9]` (iot) and `[10]`..`[15]`. The leading entries `[0]`..`[6]` DO carry their `Description`, so the defect is per-catalog-row data, not a serializer that drops the member: the member is emitted when the catalog row has it and elided when the row has none.

Why: a client that renders the lens picker, or that selects a lens on its description, sees description text for the first handful of AWS-official lenses and nothing for the rest — a null where AWS always supplies a non-empty string on an AWS_OFFICIAL lens. Code that treats `Description` as present-on-official (the model gives it a 1..1024 length, so an empty string is not a legal stand-in either) either renders blanks for most of the official catalog or faults; a diff of the emulator's catalog against AWS's reads as if those nine lenses were partially published.

Fix: the official lens catalog data behind ListLenses' state — `crate::state::OFFICIAL_LENS_CATALOG` and the projection `crate::state::OfficialLens::summary` that `ops/list_lenses.rs` pushes into its `CatalogEntry` list. The catalog rows past the first seven carry no description text, so `summary()` emits a `LensSummary` without the member; populate `Description` on every AWS_OFFICIAL row of that catalog so the projection sets it for all sixteen. The handler's filtering, ordering and paging are correct and need no change. Note this is distinct from the open issue 20261213T005123Z-wellarchitected-answer-guidance-urls-are-rewritten-to-an-internal.md, which is about guidance URLs on answers, not about lens-summary content; no open issue carries this replay key.

Traces: wellarchitected-catalog-list-lenses#task#1 (divergence key `service=wellarchitected|ListLenses|status=200->200|keys=$.LensSummaries[7]..[15]`); source under services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/ops/list_lenses.rs (lines 219-227, the OFFICIAL_LENS_CATALOG projection) and services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/state.rs (the OFFICIAL_LENS_CATALOG table and OfficialLens::summary).

## Evidence
Fixture wellarchitected-catalog-list-lenses, step task#1, operation ListLenses.

Expected (recorded AWS): HTTP 200, sixteen AWS_OFFICIAL entries in LensSummaries, EACH carrying a non-empty `Description`. Example index 7:
  {'LensName': 'Government Lens', 'LensArn': 'arn:aws:wellarchitected::aws:lens/government', 'Description': 'The Government Lens helps people understand the special context and requirements of government and how to best deliver meaningful service and policy outcomes on AWS. ...', 'LensVersion': '2024-03-26', 'Owner': 'AWS', 'LensStatus': 'PUBLISHED', 'CreatedAt': 1711045854, 'UpdatedAt': 1711045854, 'LensType': 'AWS_OFFICIAL'}
Example index 8:
  {'LensName': 'Healthcare Industry Lens', 'LensArn': 'arn:aws:wellarchitected::aws:lens/healthcare', 'Description': 'Best practices and guidance for how to design, deploy, and manage your healthcare workloads in the AWS Cloud.', 'LensVersion': '2024-06-27', ...}

Actual (emulator): HTTP 200, same lenses and same order, but no `Description` member on indices 7-15. Index 7:
  {'LensArn': 'arn:aws:wellarchitected::aws:lens/government', 'LensAlias': 'government', 'LensName': 'Government Lens', 'LensType': 'AWS_OFFICIAL', 'CreatedAt': 1711045854, 'UpdatedAt': 1711045854, 'LensVersion': '2024-03-26', 'Owner': 'AWS', 'LensStatus': 'PUBLISHED'}
Index 8:
  {'LensArn': 'arn:aws:wellarchitected::aws:lens/healthcare', 'LensAlias': 'healthcare', 'LensName': 'Healthcare Industry Lens', 'LensType': 'AWS_OFFICIAL', 'CreatedAt': 1719504669, 'UpdatedAt': 1719504669, 'LensVersion': '2024-06-27', 'Owner': 'AWS', 'LensStatus': 'PUBLISHED'}

Diverging JSON paths reported by replay: $.LensSummaries[7], [8], [9], [10], [11], [12], [13], [14], [15] — nine of sixteen. Indices [0]..[6] match, Description included, which shows the serializer emits the member whenever the catalog row supplies it.

Model evidence: smithy_query(query='shape', shape='LensSummary') on services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/smithy-model/com-amazonaws-wellarchitected-wellarchitectedapiservicelambda.json -> member 'Description': {'target': 'LensDescription', 'length': {'min': 1, 'max': 1024}}.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `wellarchitected-catalog-list-lenses`, step `task#1`.
2. The step calls wellarchitected `ListLenses` with no LensType/LensName/LensStatus filter and a page size large enough to return the whole AWS-official catalog (GET /lenses).
3. Read `$.LensSummaries` from the 200 response and project the `Description` member of every entry whose `LensType` is `AWS_OFFICIAL`.
4. Observe that entries 0-6 carry a non-empty `Description` while entries 7-15 (government, healthcare, iot and the remaining official lenses) have no `Description` member at all, where the recorded AWS response carries one on all sixteen.
5. Equivalent direct check: `ListLenses` with `LensName="Government Lens"` (or `LensType=AWS_OFFICIAL`) and confirm the returned summary has no `Description`.
