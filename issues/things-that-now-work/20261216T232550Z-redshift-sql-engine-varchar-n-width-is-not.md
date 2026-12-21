Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift.redshift-sql-varchar-width-counts-bytes-multibyte-overflow-rejected redshift.redshift-sql-varchar-overflow-of-only-trailing-blanks-is-truncated-to-the-width redshift.copy-varchar-width-counts-bytes-and-multibyte-overflow-rejected
Issue-Key: redshift.redshift-sql-varchar-width-counts-bytes-multibyte-overflow-rejected|_sql_refusal#9|AssertionError|raise AssertionError(f"the engine accepted {what}, which it must refuse")
Issue-Key: redshift.redshift-sql-varchar-overflow-of-only-trailing-blanks-is-truncated-to-the-width|run#6|AssertionError|assert stored == [(PADDED[:2], 2, PADDED[:4], 4, PADDED, len(PADDED))], (
Issue-Key: redshift.copy-varchar-width-counts-bytes-and-multibyte-overflow-rejected|run#32|AssertionError|assert (over["Status"], over.get("Error")) == ("FAILED", expected), (
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# redshift SQL engine: VARCHAR(n) width is not enforced in bytes, and a blanks-only overflow is not truncated (3 causes)

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteStatement

## Description
Three net-new causes in the emulator's Redshift SQL engine, all around VARCHAR column-width semantics. Each is listed separately below with its own failing check ids; a fixer must close all three before submitting.

Cause 1 of 3: VARCHAR(n) width is not enforced in BYTES on INSERT.
  AWS: Redshift declares VARCHAR width in bytes, not characters (recorded behavior plus the Redshift documented VARCHAR semantics; the Smithy model for redshift-data ExecuteStatement models nothing about SQL typing, so the engine behavior is 'recorded behavior only'). A value whose UTF-8 encoding exceeds the declared width is refused: the statement ends Status=FAILED carrying an Error of the engine's value-too-long class, even when the value's CHARACTER count fits.
  Emulator: a 5-byte, shorter-than-4-character value is accepted into VARCHAR(4) and the statement ends FINISHED. Replay detail: "the engine accepted a 5-byte value into VARCHAR(4), which it must refuse".
  Why: a client that sizes columns in bytes (the Redshift rule) gets silent acceptance here and a hard load/insert failure on real Redshift; data that cannot exist in AWS is storable in the emulator, so schema-width testing is worthless.
  Fix: the SQL engine's VARCHAR type/width check on INSERT — width must be compared against the UTF-8 byte length of the value, not its character count.
  Traces: redshift.redshift-sql-varchar-width-counts-bytes-multibyte-overflow-rejected

Cause 2 of 3: an overflow consisting only of trailing blanks is not truncated to the column width.
  AWS: recorded behavior only — when a VARCHAR value is longer than the column width but every byte past the width is a blank, Redshift stores the value truncated to the declared width rather than refusing it; a value that fits is stored whole.
  Emulator: the 6-byte value with a blank tail is stored whole in every column regardless of width. Replay detail: expected [(v[:2], 2, v[:4], 4, v, 6)], read [('ab    ', 6, 'ab    ', 6, 'ab    ', 6)] — the VARCHAR(2) and VARCHAR(4) columns both kept all 6 bytes.
  Why: a read-back of a padded value returns more bytes than the column can hold, so lengths and equality comparisons diverge from AWS for any client that relies on blank-padding being trimmed to the width.
  Fix: the SQL engine's VARCHAR store path — a blanks-only overflow truncates to the declared width instead of being stored verbatim.
  Traces: redshift.redshift-sql-varchar-overflow-of-only-trailing-blanks-is-truncated-to-the-width

Cause 3 of 3: COPY does not enforce VARCHAR byte width, so an over-wide load succeeds.
  AWS: recorded behavior only — a COPY of a value wider in bytes than the target VARCHAR fails the whole statement, which ends Status=FAILED with Error exactly "ERROR: Load into table '<table>' failed.  Check 'stl_load_errors' system table for details." (fixed text; the only variable part is the table name taken from the COPY statement — note the two spaces before "Check").
  Emulator: the COPY of a 9-byte, 5-character value into VARCHAR(8) ends Status='FINISHED' with Error=None.
  Why: a client validating its load pipeline sees a clean load here and a failed load plus stl_load_errors rows on real Redshift; bad data silently lands in the table.
  Fix: the COPY loader's per-column width validation (the same byte-width rule as cause 1) and the failed-load error surfaced on the statement.
  Traces: redshift.copy-varchar-width-counts-bytes-and-multibyte-overflow-rejected

## Evidence
Cause 1 — expected: statement FAILED refusing a 5-byte value into VARCHAR(4). Actual: "AssertionError: the engine accepted a 5-byte value into VARCHAR(4), which it must refuse" (check_redshift_redshift_sql_varchar_width_counts_bytes_multibyte_overflow_rejected.py line 205/166).

Cause 2 — expected: [(PADDED[:2], 2, PADDED[:4], 4, PADDED, len(PADDED))]. Actual: [('ab    ', 6, 'ab    ', 6, 'ab    ', 6)] — "a 6-byte value with a blank tail is cut to each column's width and kept whole where it fits" (check line 196).

Cause 3 — expected: (Status, Error) == ('FAILED', "ERROR: Load into table 'width_overflows' failed.  Check 'stl_load_errors' system table for details."). Actual: ('FINISHED', None) (check line 276).

## Steps to Reproduce
1. CreateCluster a single-node ra3 cluster and wait for available.
2. Via the Redshift Data API, CREATE TABLE t (id INT, val VARCHAR(4)).
3. INSERT a 5-byte multibyte value (4 characters or fewer) into val — the emulator returns FINISHED; AWS fails the statement.
4. CREATE TABLE p (a VARCHAR(2), b VARCHAR(4), c VARCHAR(6)); INSERT the 6-byte value 'ab    ' into all three, then SELECT them back — the emulator returns the full 6 bytes in every column.
5. Stage a file whose value is 9 bytes/5 characters and COPY it into a VARCHAR(8) column — the emulator's statement ends FINISHED with no Error.
