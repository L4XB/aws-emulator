Issue-Source: fix-residue
Issue-Trace: controlcatalog-catalog-list-objectives
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: controlcatalog-catalog-list-objectives controlcatalog-catalog-list-common-controls
Issue-Shape-Id: com.amazonaws.controlcatalog#ControlCatalog

# ListObjectives still omits the published objectives whose name and paragraph no source quotes

## Operation
ListObjectives

## Description
RESIDUE of the fix for
`20261206T032641Z-controlcatalog-catalog-listings-omit-published-records-and-return-emulator.md`
(now under `issues/things-that-now-work/`). That report bundled four causes over the three
library listings. `ListDomains` replays clean after the fix, and every record the report
QUOTES — the vendor and supply chain management domain, the data-encryption objective, the
cryptographic key management objective, and the five common controls of the encryption and
backup objectives — is now published under the ARN the recording binds it to, with the
report's own wording where the report quotes it.

What is left is the objective layer the report lists WITHOUT quoting a name or a paragraph:
`ListObjectives` answers HTTP 200 with a page that still omits roughly forty published
objective ARNs and still carries a comparable number of entries under identifiers this
project derives from an entry's internal slug.

THE RULE (unchanged, and the one the fix applied to the quoted records). The common-control
library is an AWS-published, account- and Region-independent read-only publication, so each
of its three listings enumerates exactly the records the publication defines: every record
under the opaque identifier AWS assigns it, with AWS's own `Name` and `Description`, and no
record the publication does not define. Smithy fixes the row SHAPE only
(`ObjectiveSummary`: `Arn` @pattern `^arn:(aws(?:[-a-z]*)?):controlcatalog:::objective/[0-9a-z]+$`,
`Name`, `Description`, `Domain`, `CreateTime`, `LastUpdateTime` all @required); WHICH records
are published, and their text, is recorded behaviour, so the recorded `ListObjectives`
response is the reference.

WHAT A FIXER NEEDS, AND WHY THIS IS FILED SEPARATELY. `Name` and `Description` are both
required on `ObjectiveSummary`, so an objective known by ARN alone has nothing to be served
with, and the published name and paragraph of the ARNs below are quoted by no report and by
no file in this checkout — the replay tool answers "recorded values withheld" for this
cluster. Closing this needs those recorded records themselves. Writing a plausible
"This control objective focuses on …" paragraph instead is the defect this family of reports
is about. The entries still served under a derived identifier cannot simply be dropped
either: each of them holds common controls that published controls of this catalog name as
the common control they implement, so dropping one would leave those controls mapped to a
record the catalog does not publish.

## Evidence
Replay of trace set simparity-wire-aws-v1 after the fix: fixture
`controlcatalog-catalog-list-domains` passes; `controlcatalog-catalog-list-objectives#task#1`
still diverges on body content only (expected 200, actual 200).

Published objective ARNs the recorded page carries and the emulator's page does not (ARN
shown by its identifier, `arn:aws:controlcatalog:::objective/{identifier}`):
2a61trs4ca77hzc2z7f6sdeb1, 3azzgv15si1e2ccfnil9nev0p, 45m3fgnyidx3hlz2w6fxrko3h,
47uwaccaflruectolwiis9i54, 4cguowiphllmnwjyb7kupvkel, 4lu7rrbpslzjjy2ctn228wmg5,
4yi2friz36ghhfowxx23zlh0b, 5j1mpx5wfti77ivi9iotl8hj0, 5jzkj6cjt7cgl8rqmj5y7z3c0,
5jzkkhnsws5bx64giyihvayql, 5q6c6z5scz5lysaaq3nznwr8z, 5w4tztj7vlnqmg5hc7ajyib0w,
6cbki30jssvmb89okox8yqncr, 6doh1hk59ak8qefx2dc8ghmds, 710tiwdcbaqxcewwfhpfu40xx,
7gb66869sqd8fneljcltxf7x7, 7u2ddk26o3sj26w4nmu4webtd, 89kh14srcuhqlaa3naz9wkyct,
8z4woj2af765fxhlxc1cn7u4y, 9hpwroit53l9ij07qtkx3jjib, 9ieqoy12x5fra900fm75aifeb,
9n8cn1asktojcsef5fu6i1x6m, 9pg1483xld7katjk6k683o8x4, 9ucn0zcov6v75qgybs43bqlb8,
a6ihee17qsvu28p9orr72ri00, aed7rhtgaxqk79ux4xihqvfxm, asbzma1bnognuxjbc67dbbbxb,
b6m4bg3ob2ykcngfb5w31or7t, bocnuusx9zdkwspm4xic6iua9, c0z9t2gnge6vkbfphixcr908w,
cqaaty0vd8g38qtj6cj9z23jz, djqr3a9apph3hg713xq8p7lht, e8q6rugyb9w5gghu92a73tqjx,
ed77in07qyp1nr2ccgkcrz7km, edg3qomhqfa64flek5ens0ooi, ekq3unwd2lg759el3ryjy3yyd,
er3l2r3tcpmgr2do0m2t8ghkm, h9ksc6g04mhzx2ewthrtktco, q5m8ag0ewo2q1gj2egt0oiw6.

Published objectives the emulator serves under the right ARN whose `Description` still
diverges, and whose recorded paragraph no source quotes: 14qj3s9axkdma059lhktc14dx
("Change management"), bfdbiwlvw3h0qvaeom9s1hrha ("Cryptographic key management", added by
the fix under the published name the report quotes, with a paragraph in this project's
voice).

The same remainder shows on `controlcatalog-catalog-list-common-controls` for the objectives
whose published common-control set is not recorded: a page filtered to such an objective
carries the records this project authored for it rather than the publication's.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set
   simparity-wire-aws-v1).
2. Fixture `controlcatalog-catalog-list-objectives`, step `task#1`: POST /objectives, collect
   `$.Objectives[].Arn` and diff the set against the recorded page's — the identifiers above
   are absent, and identifiers this project derives are present.
3. Fixture `controlcatalog-catalog-list-common-controls`: POST /common-controls filtered to
   one of the objectives whose published set is not recorded, and diff `$.CommonControls[].Arn`
   the same way.
