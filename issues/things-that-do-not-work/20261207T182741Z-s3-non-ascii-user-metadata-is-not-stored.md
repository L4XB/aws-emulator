Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.object-metadata-unicode-value-round-trip
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.object-metadata-unicode-value-round-trip|run#11|AssertionError|assert head["Metadata"]["nonascii"] == encoded_value, (
Issue-Commit: 4ad51879d023d409424dc997cc31f008049677ee

# s3: non-ASCII user metadata is not stored opaquely — an RFC 2047 base64 ('B') encoded-word is re-encoded as a quoted-printable ('Q') encoded-word, so HeadObject/GetObject do not return the bytes that were sent

> _Note: this issue was identified against the code base at commit `4ad51879d023d409424dc997cc31f008049677ee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
This issue carries 1 root cause.

Cause 1 of 1: the x-amz-meta-* user-metadata value is decoded and re-encoded by the emulator instead of being stored and returned byte-for-byte. Failing check id for this cause: s3.object-metadata-unicode-value-round-trip.

AWS: Smithy com.amazonaws.s3#PutObjectRequest$Metadata is a map<MetadataKey, MetadataValue> of plain strings, documented only as "A map of metadata to store with the object in S3", bound to the request as the x-amz-meta- header prefix; the model declares no transformation, no charset and no canonical form for the value. S3 therefore treats a user-metadata value as an opaque ASCII header value: whatever the caller puts on the wire is what HeadObject and GetObject return. Non-ASCII metadata is carried by the CALLER as an RFC 2047 encoded-word (that is the ASCII-only representation actually transmitted), and both the 'B' (base64) and 'Q' (quoted-printable) forms are just caller text — the service does not choose between them, does not decode them and does not re-emit them in another form. Recorded behavior: a value sent as '=?UTF-8?B?<base64 of the UTF-8 text>?=' comes back byte-identical from HeadObject and from GetObject, and the ASCII-only companion value in the same metadata map comes back unchanged. The requirement is the identity round trip, not any one recording's string: the fixed part is the encoded-word syntax the caller chose, and its variable part is the caller's own text.

Emulator: the value is rewritten. The replay detail is "AssertionError: expected the RFC-2047 encoded-word to survive byte-identical, sent '=?UTF-8?B?w4RNw4Raw5XDkSBTMyDml6XmnKzoqp4=?=', got '=?UTF-8?Q?=C3=84M=C3=84Z=C3=95=C3=91_S3_=E6=97=A5=E6=9C=AC=E8=AA=9E?='" — the emulator decoded the caller's base64 encoded-word, then serialized its own quoted-printable encoded-word on the read path (note it also folded the ASCII space to '_', a Q-encoding rule). The decoded text happens to be preserved here, but the stored representation is not the caller's, so the check fails on the first HeadObject and the remaining GetObject identity assertion, the ASCII-value assertion and the delete/reuse negatives in the same check were never reached.

Why: user metadata is opaque to S3 by contract, and clients depend on that. Any caller that round-trips a value through its own encoder (RFC 2047 'B' words, base64 blobs, checksums or signatures computed over the metadata header value, or a value simply compared for equality with what it wrote) sees a different string come back than it sent — so equality checks fail, signatures and digests over metadata do not verify, and a caller whose decoder only accepts the form it emitted (a strict '=?UTF-8?B?...?=' reader, as here) cannot read its own metadata back at all.

Fix: the S3 object-metadata path — the PutObject handler's capture of the x-amz-meta-* headers into object state, and the HeadObject/GetObject metadata serializer that emits them. Store the received header value as opaque bytes and emit it unchanged; remove the MIME/RFC-2047 decode-and-re-encode step from both the write and the read path so no encoded-word is ever rewritten (and no space is folded to '_'). The same opaque handling must apply to CopyObject metadata and to the multipart CreateMultipartUpload metadata, which share this state.

Traces: s3.object-metadata-unicode-value-round-trip (first assertion, on HeadObject; the identical GetObject assertion follows).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading s3.

[mismatch] s3.object-metadata-unicode-value-round-trip
  File "check_s3_object_metadata_unicode_value_round_trip.py", line 41, in run
    assert head["Metadata"]["nonascii"] == encoded_value
  AssertionError: expected the RFC-2047 encoded-word to survive byte-identical, sent '=?UTF-8?B?w4RNw4Raw5XDkSBTMyDml6XmnKzoqp4=?=', got '=?UTF-8?Q?=C3=84M=C3=84Z=C3=95=C3=91_S3_=E6=97=A5=E6=9C=AC=E8=AA=9E?='

  Request: PutObject(Bucket=<bucket>, Key='unicode-metadata.txt', Body=b'payload', Metadata={'nonascii': '=?UTF-8?B?' + base64(utf8('ÄMÄZÕÑ S3 日本語')) + '?=', 'ascii': 'PLAIN-ASCII-VALUE'}) — i.e. x-amz-meta-nonascii carries the caller's base64 ('B') encoded-word.
  Expected (AWS): HeadObject and GetObject return Metadata['nonascii'] byte-identical to the value sent (the 'B' encoded-word), Metadata['ascii'] unchanged, and the value decodes back to the original Unicode text.
  Actual (emulator): the value comes back as a quoted-printable ('Q') encoded-word with the interior space folded to '_' — a different byte string from the one stored.
  Not reached because the check aborted here: the same identity assertion on GetObject, and the delete-then-reuse negatives (GetObject -> NoSuchKey / 'The specified key does not exist.', HeadObject -> 404 / 'Not Found', then the key being reusable).

Model support (services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json): com.amazonaws.s3#Metadata is `map { key: MetadataKey, value: MetadataValue }`; PutObjectRequest$Metadata documentation is only "A map of metadata to store with the object in S3." No encoding, charset or canonicalization trait is modeled on the member or on MetadataValue.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. CreateBucket, then PutObject with Metadata={'nonascii': '=?UTF-8?B?' + base64(utf8('ÄMÄZÕÑ S3 日本語')) + '?=', 'ascii': 'PLAIN-ASCII-VALUE'}.
3. HeadObject the key and compare Metadata['nonascii'] with the exact string sent. The emulator returns a '=?UTF-8?Q?...?=' quoted-printable encoded-word (spaces folded to '_'); AWS returns the 'B' encoded-word byte-identical.
4. GetObject the same key: the same rewritten value is returned there too.
5. Re-replay s3.object-metadata-unicode-value-round-trip; it must pass before closing.
