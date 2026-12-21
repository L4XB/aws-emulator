Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-image-copy-and-usage-report
Issue-Step: task#8
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-image-copy-and-usage-report ec2-image-usage-report-client-token-replay-returns-one-report ec2-ipam-consolidated-delete-and-deprovision-lifecycle
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateImageUsageReport|2xx->2xx|$.CreateImageUsageReportResponse.reportId
Issue-Key: ec2|CreateIpamExternalResourceVerificationToken|2xx->2xx|$.CreateIpamExternalResourceVerificationTokenResponse.ipamExternalResourceVerificationToken.tokenName
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: e4b7c660ca8d437c7bcdc6b35335bc4124dbc52e

# ec2 generated report and token ids use non-AWS id shapes

> _Note: this issue was identified against the code base at commit `e4b7c660ca8d437c7bcdc6b35335bc4124dbc52e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateImageUsageReport

## Description
Two net-new divergences (owned_by=[], no stub) where a 200 response carries a server-generated identifier whose SHAPE does not match the one AWS issues. The corpus asserts these members by shape class, not by literal value (expected '<shaped-not-asserted>'), so the per-run randomness is not the finding — the identifier format is.

Cause 1 of 2: CreateImageUsageReport.reportId is minted in a shape AWS does not use.
AWS: Smithy CreateImageUsageReport output member ReportId (xmlName reportId) targets ImageUsageReportId; recorded behavior only for the literal format, and the recording asserts it as a shaped id class rather than a fixed value. EC2 mints resource ids as a short service-specific prefix followed by a fixed-width lowercase hex suffix. Hypothesis: the emulator's prefix string, and/or the suffix width, is not the one the recording's shape class accepts.
Emulator: returns reportId 'imgusgrpt-' + 17 lowercase hex characters, which the recorded shape assertion for this member rejects.
Why: clients that validate, parse or route on EC2 id prefixes (and anything that round-trips a report id into DescribeImageUsageReport* calls or stores it in a typed field) accept ids in the emulator that real EC2 would never produce, so a format bug ships undetected.
Fix: the id minting used by the CreateImageUsageReport handler (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_image_usage_report.rs and the shared resource-id generator it calls) — align prefix and suffix width with the shape AWS issues for ImageUsageReportId.
Traces: ec2-create-image-copy-and-usage-report#task#8 (representative; also ec2-image-usage-report-client-token-replay-returns-one-report#task#6).

Cause 2 of 2: CreateIpamExternalResourceVerificationToken.tokenName is minted in a shape AWS does not use.
AWS: the operation answers 200 with ipamExternalResourceVerificationToken/tokenName; recorded behavior only — the recording asserts the member by shape class. Hypothesis: AWS's tokenName is not a long 'ipam-ext-res-ver-token-<hex>' string of this form.
Emulator: returns tokenName 'ipam-ext-res-ver-token-08d4eb3180f6a3645', which fails the recorded shape class for the member.
Why: a client that persists or matches the token name (IPAM external-resource verification flows compare the name returned at creation against the one presented later) is handed a value whose shape differs from production, hiding format assumptions until the code meets real EC2.
Fix: the token-name generation in the CreateIpamExternalResourceVerificationToken handler / IPAM state (services/service-com-amazonaws-ec2-amazonec2/src/ops/create_ipam_external_resource_verification_token.rs).
Traces: ec2-ipam-consolidated-delete-and-deprovision-lifecycle#task#16.

## Evidence
Cause 1 — ec2-create-image-copy-and-usage-report#task#8 (200 both sides): `$.CreateImageUsageReportResponse.reportId: value_mismatch (expected '<shaped-not-asserted>', got 'imgusgrpt-08d4ecd3eef54f7c3')` — i.e. the member is asserted by shape and the emulator's value fails that shape. affected also: ec2-image-usage-report-client-token-replay-returns-one-report#task#6.
Cause 2 — ec2-ipam-consolidated-delete-and-deprovision-lifecycle#task#16 (200 both sides): `$.CreateIpamExternalResourceVerificationTokenResponse.ipamExternalResourceVerificationToken.tokenName: value_mismatch (expected '<shaped-not-asserted>', got 'ipam-ext-res-ver-token-08d4eb3180f6a3645')`.
Both clusters returned with owned_by=[] and stub_path="".

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay ec2-create-image-copy-and-usage-report step task#8 and inspect CreateImageUsageReportResponse/reportId against the shape class the corpus asserts.
3. Replay ec2-ipam-consolidated-delete-and-deprovision-lifecycle step task#16 and inspect ipamExternalResourceVerificationToken/tokenName the same way.
4. Both steps must pass (shape-conformant ids) before closing.
