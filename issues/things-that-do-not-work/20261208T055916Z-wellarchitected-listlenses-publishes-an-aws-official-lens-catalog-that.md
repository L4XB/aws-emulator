Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-catalog-list-lenses
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-catalog-list-lenses
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|ListLenses|2xx->2xx|$.LensSummaries[*]
Issue-Commit: 684e249186027a58bdc07900eb4f7ecce5218923

# ListLenses publishes an AWS-official lens catalog that omits the Government Lens and abridges published descriptions

> _Note: this issue was identified against the code base at commit `684e249186027a58bdc07900eb4f7ecce5218923`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListLenses

## Description
`ListLenses` answers 200 with a `LensSummaries` list whose AWS-official rows do not match the lens library AWS publishes: one published lens is absent from the catalog altogether, and at least one row carries a shortened rewrite of the lens's published description instead of the published text. Both causes are in the same static catalog (`OFFICIAL_LENS_CATALOG`) and surfaced by the same replayed step.

Cause 1 of 2: the Government Lens is not in the catalog at all.
  AWS: `ListLenses` (Smithy: ListLenses GET /lenses -> ListLensesOutput$LensSummaries of LensSummary; LensSummary members LensArn/LensAlias/LensName/LensType/Description/CreatedAt/UpdatedAt/LensVersion/Owner/LensStatus) reports one `LensSummary` per lens in the published library, including the AWS-official lens whose `LensArn` is `arn:aws:wellarchitected::aws:lens/government`, `LensName` "Government Lens", `LensType` `AWS_OFFICIAL`, `LensStatus` `PUBLISHED`, `Owner` the AWS publisher, and the paragraph AWS's lens catalog publishes for it as `Description` (recorded behavior only for the per-lens content: the model constrains the shape, not the catalog's rows; the recording shows that lens present in the library at the position between the Generative AI lens and the Games Industry lens group).
  Emulator: the catalog it serves contains no `government` row at all — the alias is not among the official aliases the service knows and no catalog row carries that content — so the Government Lens never appears in any page, every official lens that AWS serves after it is reported one position earlier than AWS reports it, and the last lens of the library falls off the end of the response (the replay reports `$.LensSummaries[7]` through `$.LensSummaries[15]` as `missing`, with `$.LensSummaries[15]` having no counterpart in the emulator's output at all).
  Why: a client discovering the lens library (populating a lens picker, resolving a lens by name, or paging with `MaxResults`/`NextToken` and indexing into the result) never sees the Government Lens and sees every lens past it at the wrong offset; code that applies that lens to a workload after discovering it cannot find it, and a page boundary computed from the response lands on a different lens than it does against AWS.
  Fix: the operation's state — the static AWS-official lens catalog the handler pages over (its row set and the published order of the rows), not the handler's filtering or paging logic, which is already driven off that table.
  Traces: wellarchitected-catalog-list-lenses#task#1.

Cause 2 of 2: a published lens description is served abridged.
  AWS: `LensSummary$Description` (Smithy: LensSummary.Description -> LensDescription, @length min 1 max 1024) carries the description AWS's lens catalog publishes for that lens, whole. For the Financial Services Industry Lens (`arn:aws:wellarchitected::aws:lens/financialservices`, `LensVersion` 2024-06-27) the recording shows the full published paragraph: it states what the lens identifies, that this is based on experience working with financial institutions worldwide, that it provides guidance on guardrails for technology teams, that the lens describes building transparency and auditability into the AWS environment, and that it offers suggestions for controls to expedite adoption of new services while managing cost — ending at its last sentence. The fixed text here is the lens's own published prose; nothing in it is taken from the request or from emulator state (recorded behavior only — the model constrains only the member's length).
  Emulator: it serves a one-sentence rewrite for that lens, ending "...that are intended to address the requirements of financial institutions and their regulators.", dropping the remainder of the published paragraph (replay: `$.LensSummaries[5]` mismatched on `Description` while every other member of that row matched).
  Why: a client that renders or indexes a lens's description shows a description AWS does not publish; a paragraph cut back to one sentence reads as the lens's whole description, so text comparisons, search over the catalog and anything cached from a real account disagree with the emulator.
  Fix: the operation's state — that lens's row in the AWS-official lens catalog must carry its published description to its last sentence; the serializer and handler already pass the row through unchanged.
  Traces: wellarchitected-catalog-list-lenses#task#1.

Not related to the two open wellarchitected issues, which are both about `ListAnswers` (`20261120T200450Z-wellarchitected-listanswers-refuses-an-undefined-pillarid-with-a-constant.md` and `20261206T164031Z-wellarchitected-listanswers-hands-out-a-nexttoken-whose-form-diverges.md`); neither covers the lens catalog.

## Evidence
Replayed step `wellarchitected-catalog-list-lenses#task#1` (ListLenses, expected 200, actual 200) — verdict mismatch on 10 list positions: `$.LensSummaries[5]`, `$.LensSummaries[7]`, `$.LensSummaries[8]`, `$.LensSummaries[9]`, `$.LensSummaries[10]`, `$.LensSummaries[11]`, `$.LensSummaries[12]`, `$.LensSummaries[13]`, `$.LensSummaries[14]`, `$.LensSummaries[15]`.

`$.LensSummaries[5]` — expected `LensName` "Financial Services Industry Lens", `LensArn` arn:aws:wellarchitected::aws:lens/financialservices, `LensVersion` 2024-06-27, `LensType` AWS_OFFICIAL, `LensStatus` PUBLISHED, with the FULL published paragraph as `Description` ("...identifies best practices for security, data privacy, and resiliency that are intended to address the requirements of financial institutions based on our experience working with financial institutions worldwide. It provides guidance on guardrails for technology teams to implement and confidently use AWS to build and deploy applications. This Lens describes the process of building transparency and auditability into your AWS environment. It also offers suggestions for controls to help you expedite adoption of new services into your environment while managing the cost of your IT services."). Actual: same lens, same ARN/version/instants, but `Description` = "The Financial Services Industry Lens identifies best practices for security, data privacy, and resiliency that are intended to address the requirements of financial institutions and their regulators."

`$.LensSummaries[7]` — expected `LensName` "Government Lens", `LensArn` arn:aws:wellarchitected::aws:lens/government, with its published description paragraph. The emulator serves no such lens in any position: the catalog it pages over holds 15 AWS-official rows (framework, connectedmobility, containerbuild, dataanalytics, devops, financialservices, genai, games, healthcareindustry, iot, machinelearning, migration, sap, serverless, softwareasaservice) and no `government` row, so positions 7..14 report the next lens up and expected position 15 has no counterpart at all.

Status and HTTP shape agree (200 vs 200); the divergence is entirely in the catalog content and in the list positions that follow from it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture `wellarchitected-catalog-list-lenses`, step `task#1`: `GET /lenses` (ListLenses) with no filters, i.e. the whole AWS-official lens library.
2. Compare the returned `LensSummaries` against the recorded response element by element.
3. Position 5 (Financial Services Industry Lens) comes back with a one-sentence `Description` instead of the lens's full published paragraph.
4. No element of the response carries `LensArn` `arn:aws:wellarchitected::aws:lens/government` / `LensName` "Government Lens"; every lens AWS serves after it is returned one position earlier and the final recorded lens is absent from the response entirely.
