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
Issue-Commit: d737b3e401ee4886a3e3f26e9b3bec2a101ae0b2

# ListLenses serves AWS-official lens summaries with substituted descriptions and timestamps

> _Note: this issue was identified against the code base at commit `d737b3e401ee4886a3e3f26e9b3bec2a101ae0b2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLenses

## Description
Cause 1 of 1 — the AWS-official lens catalog the emulator serves from ListLenses carries placeholder metadata instead of the published metadata for nine of its entries (indices 7 through 15), and adds a member AWS does not return.
AWS: Smithy: ListLenses, http GET /lenses, code 200, output LensSummaries: list<LensSummary>; LensSummary members LensArn, LensAlias, LensName, LensType (enum), Description (@length 1..1024), CreatedAt/UpdatedAt (Timestamp), LensVersion (@length 1..32), Owner, LensStatus (enum). The published text of each AWS-official lens is recorded behavior only: the recording shows, for example, the Government Lens carrying its full published Description ("The Government Lens helps people understand the special context and requirements of government and how to best deliver meaningful service and policy outcomes on AWS...") and a CreatedAt/UpdatedAt pair equal to the lens's actual publication instant, and it returns no LensAlias member for these AWS-official summaries.
Emulator: for those entries it substitutes a generated one-line Description of the form "Best practices for <LensName minus the word Lens> workload" (Government Lens -> 'Best practices for Government workload', Healthcare Industry Lens -> 'Best practices for Healthcare Industry workload'), replaces CreatedAt/UpdatedAt with a midnight-rounded timestamp instead of the recorded publication instant, and adds a LensAlias member ('government', 'healthcare', ...) that the recorded response does not carry. LensArn, LensName, LensVersion, Owner, LensStatus and LensType match.
Why: a client that presents the lens catalog to a user shows placeholder prose instead of the lens's real description, and a client that keys or sorts on CreatedAt/UpdatedAt, or that treats the summary shape as exactly AWS's, sees values and a member that do not correspond to the live service.
Fix: the AWS-official lens catalog data seeded in the wellarchitected ops crate and the ListLenses handler's LensSummary serializer (which must not emit LensAlias for these entries).
Traces: wellarchitected-catalog-list-lenses#task#1.

## Evidence
Replay of simparity-wire-aws-v1, fixture wellarchitected-catalog-list-lenses step task#1, GET /lenses (status 200 on both sides). Diverging keys: $.LensSummaries[7] through $.LensSummaries[15]. Example (index 7): expected {'LensName': 'Government Lens', 'LensArn': 'arn:aws:wellarchitected::aws:lens/government', 'Description': 'The Government Lens helps people understand the special context and requirements of government and how to best deliver meaningful service and policy outcomes on AWS. ...', 'LensVersion': '2024-03-26', 'Owner': 'AWS', 'LensStatus': 'PUBLISHED', 'CreatedAt': 1711045854, 'UpdatedAt': 1711045854, 'LensType': 'AWS_OFFICIAL'}; got {'LensArn': 'arn:aws:wellarchitected::aws:lens/government', 'LensAlias': 'government', 'LensName': 'Government Lens', 'LensType': 'AWS_OFFICIAL', 'Description': 'Best practices for Government workload', 'CreatedAt': 1711411200, 'UpdatedAt': 1711411200, 'LensVersion': '2024-03-26', 'Owner': 'AWS', 'LensStatus': 'PUBLISHED'}. Index 8 (Healthcare Industry Lens) diverges identically: expected the published description, got 'Best practices for Healthcare Industry workload', CreatedAt 1719446400 instead of 1719504669. Model consulted: Smithy ListLenses operation and LensSummary shape.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay fixture wellarchitected-catalog-list-lenses step task#1: GET /lenses.
3. Compare LensSummaries[7..15] against the recorded response — Description, CreatedAt, UpdatedAt and the presence of LensAlias diverge.
