Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: quicksight.asset-bundle-import-requires-exactly-one-source-rejected
Issue-Shape-Id: com.amazonaws.quicksight#QuickSight_20180401
Issue-Key: quicksight.asset-bundle-import-requires-exactly-one-source-rejected|run#18|AssertionError|assert got == ("InvalidParameterValueException", _NEITHER), (
Issue-Commit: 658e5b5a8e2042c03ddbb7980e1179f8cf254737

# quicksight: StartAssetBundleImportJob answers one generic message for both AssetBundleImportSource refusals instead of AWS's two distinct messages

> _Note: this issue was identified against the code base at commit `658e5b5a8e2042c03ddbb7980e1179f8cf254737`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAssetBundleImportJob

## Description
1 net-new cause.

Cause 1 of 1: StartAssetBundleImportJob refuses an AssetBundleImportSource that names no file, and one that names both Body and S3Uri, with a single emulator-authored InvalidParameterValueException message. AWS distinguishes the two cases with two different messages, and both name the shape member `AssetBundleInputSource`.
Failing check ids: quicksight.asset-bundle-import-requires-exactly-one-source-rejected

AWS: Smithy (services/service-com-amazonaws-quicksight-quicksight-20180401/smithy-model/com-amazonaws-quicksight-quicksight-20180401.json) models StartAssetBundleImportJobRequest.AssetBundleImportSource as @required, targeting the AssetBundleImportSource structure whose only members are Body (AssetBundleImportBodyBlob, @length 0..20971520, @sensitive) and S3Uri (@pattern ^(https|s3)://([^/]+)/?(.*)$); neither is @required, so "exactly one" is a service-side rule the model does not state. InvalidParameterValueException is errorKind client, httpError 400. The recorded behavior shows AWS refuses both degenerate forms with HTTP 400 / code `InvalidParameterValueException` and two distinct, fixed messages:
  - no source given: "Both AssetBundleInputSource.S3Uri and AssetBundleInputSource.Body are null in the request - one or the other must be set"
  - both given: "Both AssetBundleInputSource.S3Uri and AssetBundleInputSource.Body are present in the request - only one should be set"
Both strings are entirely FIXED text — they carry no value from the request or from state (no job id, no account id, no URI, no limit). The only variable part of the response is RequestId, which is per-run and not part of the requirement. Note AWS words the member as `AssetBundleInputSource` (Input, not Import) in these messages.

Emulator: the refusal carries the right code and status but the wrong text. The replay recorded the no-source call refused with ('InvalidParameterValueException', 'Invalid AssetBundleImportSource. Exactly one of Body and S3Uri must name the asset bundle file to import'). That string comes from `crate::state::asset_bundle_import_source_message()`, a single constant used for the one `ImportSource::named_by(..) == None` branch, which collapses the two AWS cases ((None, None) and (Some, Some)) into one arm — so the both-sources call is refused with the same text as well. The check asserts the no-source message first and stops there, so the both-sources assertion is not separately recorded, but the handler has only one message for both.

Why: a client that branches on the refusal text — or a test/snapshot asserting the message AWS documents for a malformed import source — cannot tell "you named no file" from "you named two files" against the emulator, and any comparison against AWS's message fails outright. The error message is part of the contract for this refusal class, so an emulator-authored string is a fidelity defect even though the code and status are right.

Fix: the validation of AssetBundleImportSource in the StartAssetBundleImportJob handler, and the message constant it draws on in this service's state module. The single `None` arm must split into the two cases (both members absent, both members present) and each must emit AWS's own fixed text, spelled with the `AssetBundleInputSource.S3Uri` / `AssetBundleInputSource.Body` member names AWS uses; the status (400) and code (InvalidParameterValueException) already match and must not change. The downstream behavior the same check exercises — a refused start records no job (DescribeAssetBundleImportJob answers ResourceNotFoundException) and creates no prefixed theme — must stay as it is.

Traces: services/service-com-amazonaws-quicksight-quicksight-20180401/src/ops/start_asset_bundle_import_job.rs lines 225-238 (the single refusal) and lines 474-483 (`ImportSource::named_by`, whose `_ => None` arm merges (None,None) with (Some,Some)); the message itself is `crate::state::asset_bundle_import_source_message()`. Failing check: quicksight.asset-bundle-import-requires-exactly-one-source-rejected.

## Evidence
Check quicksight.asset-bundle-import-requires-exactly-one-source-rejected, line 146:

  assert got == ("InvalidParameterValueException", _NEITHER)
  AssertionError: an import with no source was refused with ('InvalidParameterValueException', 'Invalid AssetBundleImportSource. Exactly one of Body and S3Uri must name the asset bundle file to import')

Expected (AWS), for StartAssetBundleImportJob with AssetBundleImportSource={}:
  HTTP 400, Code=InvalidParameterValueException,
  Message="Both AssetBundleInputSource.S3Uri and AssetBundleInputSource.Body are null in the request - one or the other must be set"

Expected (AWS), for the same call with AssetBundleImportSource={"Body": <zip bytes>, "S3Uri": "s3://<bucket>/<key>"}:
  HTTP 400, Code=InvalidParameterValueException,
  Message="Both AssetBundleInputSource.S3Uri and AssetBundleInputSource.Body are present in the request - only one should be set"

Actual (emulator), for BOTH calls:
  HTTP 400, Code=InvalidParameterValueException,
  Message="Invalid AssetBundleImportSource. Exactly one of Body and S3Uri must name the asset bundle file to import"

Fixed vs variable text: in both AWS messages the whole string is fixed; nothing in them is taken from the request or from emulator state. The emulator's string is not AWS's wording in either case, and is identical across the two cases where AWS's differ.

## Steps to Reproduce
1. Subscribe the QuickSight account, then CreateTheme a theme (BaseThemeId=MIDNIGHT) in the account.
2. StartAssetBundleExportJob for that theme's ARN (ExportFormat=QUICKSIGHT_JSON), poll DescribeAssetBundleExportJob to SUCCESSFUL and download the zip from DownloadUrl.
3. Call StartAssetBundleImportJob with AwsAccountId=<account>, AssetBundleImportJobId=<fresh id>, AssetBundleImportSource={} (no Body, no S3Uri), OverrideParameters={"ResourceIdOverrideConfiguration":{"PrefixForAllResources":"<prefix>-"}}, FailureAction=ROLLBACK.
   Observe: code InvalidParameterValueException (correct) with message "Invalid AssetBundleImportSource. Exactly one of Body and S3Uri must name the asset bundle file to import" instead of "Both AssetBundleInputSource.S3Uri and AssetBundleInputSource.Body are null in the request - one or the other must be set".
4. Repeat with AssetBundleImportSource={"Body": <the downloaded zip bytes>, "S3Uri": "s3://amzn-s3-demo-bucket/bundle.zip"}.
   Observe: the SAME message, instead of "Both AssetBundleInputSource.S3Uri and AssetBundleInputSource.Body are present in the request - only one should be set".
5. Replay quicksight.asset-bundle-import-requires-exactly-one-source-rejected to confirm.
