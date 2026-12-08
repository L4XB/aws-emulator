Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.signed-iso-8859-1-header-bytes-are-signed-as-sent-and-stored
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.signed-iso-8859-1-header-bytes-are-signed-as-sent-and-stored|run#14|AssertionError|assert got == (_DISPOSITION, {"author": _AUTHOR_READ}), f"HeadObject returned {got!r}"
Issue-Commit: 8bc6fcf398f8d850f4cda4da7cfc8d6ce8ac5e87

# s3: PutObject silently drops a Content-Disposition whose value carries non-ASCII (ISO-8859-1) bytes — HeadObject and GetObject then omit the Content-Disposition response header

> _Note: this issue was identified against the code base at commit `8bc6fcf398f8d850f4cda4da7cfc8d6ce8ac5e87`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
1 cause, grounded in 1 failing check.

Cause 1 of 1: a PutObject that is accepted (HTTP 200) with a Content-Disposition request header whose value contains non-ASCII bytes sent as ISO-8859-1 does not store that header, so the object's subsequent HeadObject/GetObject carry no Content-Disposition at all.

AWS: Smithy (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json) models PutObject input member ContentDisposition bound to the HTTP header 'Content-Disposition', and both HeadObject and GetObject output a ContentDisposition member bound to the same response header. S3 stores the system metadata header as the bytes it was given (the request was signed over the bytes as sent, so the signature verifies) and replays it on every read of that object; it is an opaque byte string with no charset normalisation and no modelled constraint. The sibling user-metadata member on the same request (Metadata, httpPrefixHeaders 'x-amz-meta-') is handled correctly by the emulator in this same recording — it is returned RFC 2047 encoded as UTF-8 — so the divergence is confined to the system header. Recorded behavior: the PUT answers 200 and the following HeadObject must report ContentDisposition equal to the value sent.

Emulator: the PUT is accepted with 200 and the body/metadata round-trip, but HeadObject returns no ContentDisposition member (and, by the same read path, GetObject would not either). The check's HeadObject observation is (ContentDisposition, Metadata) = (None, {'author': '=?UTF-8?Q?Jos=C3=A9_N=C3=BA=C3=B1ez?='}) where the expected observation is ('attachment; filename="<non-ascii-filename>"', {'author': '=?UTF-8?Q?...?='}): the value sent is absent, not mangled. There is no refusal and no error code — the header is accepted on the wire and then lost in storage.

Why: Content-Disposition is how a client controls browser download behaviour and the suggested filename, and non-ASCII filenames are the normal case for this header. A client that sets it on upload and relies on S3 replaying it on GET sees the object served with no disposition at all: the browser inlines the object instead of downloading it, and the filename the uploader chose is lost. A client that reads HeadObject to verify its own upload concludes the write did not take effect.

Fix: the s3 crate's PutObject handler — the step that captures the request's system metadata headers (Cache-Control, Content-Disposition, Content-Encoding, Content-Language, Content-Type, Expires) into object state — must retain the Content-Disposition value as the raw bytes received rather than discarding values that are not ASCII-decodable, and the HeadObject/GetObject response serializer must emit the stored value on the Content-Disposition response header.

Traces: s3.signed-iso-8859-1-header-bytes-are-signed-as-sent-and-stored.

## Evidence
Expected (AWS), after a 200 PutObject carrying Content-Disposition with ISO-8859-1 bytes and x-amz-meta-author with the same bytes:
  HeadObject -> (ContentDisposition, Metadata) == ('attachment; filename="r\u00e9sum\u00e9.pdf"', {'author': '=?UTF-8?Q?Jos=C3=A9_N=C3=BA=C3=B1ez?='})
  GetObject  -> the same pair plus the exact body bytes

Actual (emulator):
  [mismatch] s3.signed-iso-8859-1-header-bytes-are-signed-as-sent-and-stored
    File "check_s3_signed_iso_8859_1_header_bytes_are_signed_as_sent_and_stored.py", line 140, in run
    assert got == (_DISPOSITION, {"author": _AUTHOR_READ}), f"HeadObject returned {got!r}"
    AssertionError: HeadObject returned (None, {'author': '=?UTF-8?Q?Jos=C3=A9_N=C3=BA=C3=B1ez?='})

The Metadata half matches; ContentDisposition is None where the value sent was required. The disposition string and the author name above are the request's values filling the template — the requirement is that whatever Content-Disposition bytes the accepted PUT carried are the bytes read back, for any value.

## Steps to Reproduce
1. CreateBucket in the run's region.
2. Hand-sign a SigV4 PutObject whose canonical request is hashed over the bytes as sent (ISO-8859-1), carrying Content-Type: application/pdf, Content-Disposition: attachment; filename="<a filename with non-ASCII characters>" and x-amz-meta-author: <a name with non-ASCII characters>.
3. Observe the PUT is accepted with HTTP 200.
4. HeadObject (and GetObject) the same key and observe the response carries no Content-Disposition header, while x-amz-meta-author is returned RFC 2047 encoded.
5. Replay check: s3.signed-iso-8859-1-header-bytes-are-signed-as-sent-and-stored
