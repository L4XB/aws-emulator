Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.costandusagereportservice#AWSOrigamiServiceGatewayService
Issue-Commit: 1f24dcc94bfd72b1a36c273ff5ffbfd4ca19a0ff

# The delivery-grant check judges s3:PutObject on the S3Prefix directory, not on the path the delivery actually writes, contradicting its own doc

_Filed: 2026-12-23T00:04:53Z_
_Operation: PutReportDefinition | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1f24dcc94bfd72b1a36c273ff5ffbfd4ca19a0ff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Both operations that accept a `ReportDefinition` (`PutReportDefinition` first, then `ModifyReportDefinition`) gate the definition on `crate::state::validate_delivery_grant`, which evaluates the destination bucket policy for `s3:PutObject` on the resource built by `delivered_object_arn`. That resource is `arn:aws:s3:::<S3Bucket>/<S3Prefix>/` — the prefix DIRECTORY, with an empty key for a definition that names no prefix (`arn:aws:s3:::<S3Bucket>/`). But the only object a delivery of that definition ever writes is the manifest at `<S3Prefix><ReportName>/<ReportName>-Manifest.json` (`manifest_key`), one segment deeper. `delivered_object_arn`'s own doc asserts the two are the same path, and they are not.

Because the policy element is the PATTERN and the request resource is the VALUE (`wildcard_match`: "A `*` or `?` the DOCUMENT wrote is a wildcard; one that arrived as part of a substituted value is the character itself"), a bucket policy whose object statement names exactly the path the delivery writes — `arn:aws:s3:::<bucket>/<S3Prefix>/<ReportName>/*` — does not match the judged resource `arn:aws:s3:::<bucket>/<S3Prefix>/`. `grants_delivery` is then false, so:

* `PutReportDefinition` and `ModifyReportDefinition` refuse the definition with `ValidationException` "Failed to verify customer bucket permission..." and persist nothing, even though the write the check exists to protect is permitted by that policy; and
* for a definition already stored, `perform_delivery` takes the same reading through `delivery_destination` and records `LAST_STATUS_ERROR_PERMISSIONS` for a destination whose policy does allow the manifest write.

The gate itself is correct and in scope (it was introduced by a now-fixed issue); what is wrong is WHICH resource it is evaluated against. This is distinct from the fixed "never verifies the delivery grant" and "never records a report delivery" issues.

## Evidence

The claim, in this crate, that the judged path IS the written path — services/.../src/state/delivery_grant.rs:205-222:

```
/// The ARN of the objects a delivery of `definition` writes: the destination bucket and the
/// prefix the report's files are written below ("The prefix that Amazon Web Services adds to
/// the report name when Amazon Web Services delivers the report" — the modelled doc for
/// `S3Prefix`).
...
/// the prefix itself: a policy that grants the bucket's objects
/// (`arn:aws:s3:::<bucket>/*`) covers it, while one that grants an unrelated prefix does not.
/// The prefix itself is the one the delivery writes below
/// ([`super::delivery_prefix`]), so the path the grant is judged on is the path the report's
/// files land under.
fn delivered_object_arn(definition: &ReportDefinition) -> String {
    ::service_com_amazonaws_s3_amazons3::state::object_arn(
        &definition.s3_bucket,
        &super::delivery_prefix(definition),
    )
}
```

The path the files actually land under — services/.../src/state/delivery.rs:315-328:

```
/// The key a delivery of `definition` writes the report's manifest at:
/// `<S3Prefix>/<ReportName>/<ReportName>-Manifest.json`.
...
fn manifest_key(definition: &ReportDefinition) -> String {
    format!(
        "{}{}/{}{MANIFEST_SUFFIX}",
        delivery_prefix(definition),
        definition.report_name,
        definition.report_name
    )
}
```

so `delivery_prefix` alone (`services/.../src/state/delivery.rs:92-97`, `"" => String::new(), prefix => format!("{prefix}/")`) is a strict prefix of the written key, and for an absent `S3Prefix` the judged resource is `arn:aws:s3:::<bucket>/` — `object_arn(bucket, "")`, an object ARN with an empty key (services/service-com-amazonaws-s3-amazons3/src/state.rs:1911-1913: `format!("{}/{key}", bucket_arn(bucket))`).

The grant conjunction that consumes it — services/.../src/state/delivery_grant.rs:188-202: `BUCKET_DELIVERY_ACTIONS.iter().map(...).chain(::std::iter::once((OBJECT_DELIVERY_ACTION, objects.as_str()))).all(|(action, resource)| ... resource_decision(policy, &request) == Decision::Allowed)`.

The matcher direction that makes the mismatch decisive — services/common/src/iam_authorization.rs:1528-1530: "A `*` or `?` the DOCUMENT wrote is a wildcard; one that arrived as part of a substituted value is the character itself, because a variable's value is text the request supplied rather than a pattern the document stated."

Test coverage: tests/all/bucket_delivery_grant.rs pins a row granting `arn:aws:s3:::{bucket}/{PREFIX}/*` as served (line 402-425, "the write granted under the delivery prefix alone", `served: true`) and a row granting `arn:aws:s3:::{bucket}/elsewhere/*` as refused (line 523-546). NO row grants the report's own delivery path `.../{PREFIX}/{report}/*`, so the divergence this issue describes is unpinned by any existing test.

## Steps to Reproduce

1. Mount this service and the S3 emulator on one engine; create bucket `cur-dest`.
2. Put a bucket policy on `cur-dest` granting `billingreports.amazonaws.com` `s3:GetBucketAcl` and `s3:GetBucketPolicy` on `arn:aws:s3:::cur-dest`, and `s3:PutObject` on `arn:aws:s3:::cur-dest/reports/my-report/*` — exactly the path `manifest_key` writes under for `S3Prefix="reports"`, `ReportName="my-report"`.
3. Call `PutReportDefinition` with `ReportDefinition.ReportName="my-report"`, `S3Bucket="cur-dest"`, `S3Prefix="reports"`, `S3Region="us-east-1"` and otherwise minimal members.
4. Observe HTTP 400 `ValidationException` with `Message` "Failed to verify customer bucket permission. accountId= <acct>, bucket name: cur-dest, bucket region: us-east-1" and no definition stored, because `grants_delivery` asked about `arn:aws:s3:::cur-dest/reports/` rather than about `reports/my-report/my-report-Manifest.json`, the only object the delivery would write.
5. Widen the policy's object statement to `arn:aws:s3:::cur-dest/reports/*` and repeat: the identical call is now served, showing the refusal turns on the judged prefix path rather than on whether the manifest write is permitted.
