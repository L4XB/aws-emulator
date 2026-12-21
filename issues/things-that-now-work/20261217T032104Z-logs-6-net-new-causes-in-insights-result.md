Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-bin-in-fields-floors-each-event-to-its-utc-hour logs.insights-frommillis-truncates-toward-zero-and-floors-negative-epochs logs.insights-ispresent-reads-null-and-empty-values-as-absent logs.insights-isvalidip-judges-address-notations-and-groups-by-verdict logs.insights-parse-of-an-extracted-field-keeps-unmatched-events logs.insights-tomillis-yields-nothing-for-non-timestamp-fields
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-bin-in-fields-floors-each-event-to-its-utc-hour|run#14|AssertionError|assert got == want, f"per-event (seq, bin(1h), datefloor) were {got!r}, expected {want!r}"
Issue-Key: logs.insights-frommillis-truncates-toward-zero-and-floors-negative-epochs|run#16|AssertionError|assert float(row.get("hour_ceil", "nan")) == float(next_hour), (
Issue-Key: logs.insights-ispresent-reads-null-and-empty-values-as-absent|run#16|AssertionError|assert got == want, f"ispresent per event and field: expected {want!r}, got {got!r}"
Issue-Key: logs.insights-isvalidip-judges-address-notations-and-groups-by-verdict|run#19|AssertionError|assert rows == want, f"{per_event!r} returned {rows!r}; expected {want!r}"
Issue-Key: logs.insights-parse-of-an-extracted-field-keeps-unmatched-events|run#14|AssertionError|assert got == expected, f"chained parse returned {got!r}, expected {expected!r}"
Issue-Key: logs.insights-tomillis-yields-nothing-for-non-timestamp-fields|run#15|AssertionError|assert keys == [["binned", "lower", "seq"]] * len(stamps), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# logs: 6 net-new causes in Insights result evaluation — bin() in fields yields null, dateCeil/fromMillis arithmetic, ispresent on null/empty, isValidIp verdicts, chained parse over-consumes, toMillis of a non-timestamp

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery / GetQueryResults

## Description
Six independent evaluation defects: the queries compile, but the rows the emulator returns differ from AWS's. AWS reference is recorded behavior only in each case (the Smithy model describes only the result envelope, not the query language's semantics).

Cause 1 of 6: `bin()` used in a fields command yields null. AWS floors each event's timestamp to the bucket, so `fields bin(1h)` returns the same value `datefloor` does for that event. Emulator: every row's bin(1h) cell is None while datefloor is correct.
Check: logs.insights-bin-in-fields-floors-each-event-to-its-utc-hour

Cause 2 of 6: dateCeil over fromMillis is wrong at the epoch and for negative epochs. AWS: `dateceil(fromMillis(0), 1h)` = 3600000 (ceiling to the next hour boundary), and fromMillis truncates toward zero / floors negative epochs. Emulator: dateceil(fromMillis(0),1h) = 0.
Check: logs.insights-frommillis-truncates-toward-zero-and-floors-negative-epochs

Cause 3 of 6: `ispresent` treats null and empty-string values as present. AWS: a field whose value is null or '' reads as ABSENT (0); only a real value reads 1. Emulator: for the event carrying every field it answers 1 for the null and the empty value (p_nul=1, p_blank=1 where 0 is required).
Check: logs.insights-ispresent-reads-null-and-empty-values-as-absent

Cause 4 of 6: `isValidIp` verdicts differ for two notations. AWS: an IPv4 address with a leading-zero octet is VALID (1) and an address with a leading space is INVALID (0). Emulator: the leading-zero octet reads 0 and the leading space reads 1 — both inverted.
Check: logs.insights-isvalidip-judges-address-notations-and-groups-by-verdict

Cause 5 of 6: a `parse` over a previously extracted field consumes trailing text. AWS: chaining parse on an extracted field matches only the pattern's extent, so `path` is '/api/v1/users/ana' and `user` is 'ana'. Emulator: each captured value keeps the trailing remainder ('/api/v1/users/ana served', 'ana served').
Check: logs.insights-parse-of-an-extracted-field-keeps-unmatched-events

Cause 6 of 6: `toMillis` of a non-timestamp field emits a value. AWS: toMillis over a field that is not a timestamp yields nothing, so the row carries no such column. Emulator: the row carries an `of_digits` value (e.g. '40') beside the valid columns.
Check: logs.insights-tomillis-yields-nothing-for-non-timestamp-fields

Why: every one of these silently returns WRONG data rather than an error. A client binning events for a time series gets null buckets; one filtering on ispresent keeps events whose field is empty; an IP allow/deny decision built on isValidIp inverts two notations; a parsed field carries trailing garbage into downstream filters and stats; and a toMillis column appears where AWS returns none, breaking row shape assumptions.
Fix: the Insights expression evaluator / result projection in the CloudWatch Logs handler (bin in a fields projection, dateCeil+fromMillis arithmetic, presence semantics for null/empty, the isValidIp notation table, parse anchoring on an extracted field, and toMillis' type guard).

## Evidence
logs.insights-bin-in-fields-floors-each-event-to-its-utc-hour: per-event (seq, bin(1h), datefloor) were [('0', None, '2026-12-17 00:00:00.000'), ...], expected [('0', '2026-12-17 00:00:00.000', '2026-12-17 00:00:00.000'), ...]
logs.insights-frommillis-truncates-toward-zero-and-floors-negative-epochs: m01: dateceil(fromMillis(0), 1h) = '0', expected 3600000
logs.insights-ispresent-reads-null-and-empty-values-as-absent: expected {'full': {'p_nul': '0', 'p_blank': '0', ...}}, got {'full': {'p_nul': '1', 'p_blank': '1', ...}}
logs.insights-isvalidip-judges-address-notations-and-groups-by-verdict: got e04-leading-zero-octet ok='0' and e08-leading-space ok='1'; expected ok='1' and ok='0' respectively
logs.insights-parse-of-an-extracted-field-keeps-unmatched-events: returned [{'seq': '1', 'path': '/api/v1/users/ana served', 'user': 'ana served'}, ...], expected [{'seq': '1', 'path': '/api/v1/users/ana', 'user': 'ana'}, ...]
logs.insights-tomillis-yields-nothing-for-non-timestamp-fields: expected only seq, lower and binned per row (no toMillis of a non-timestamp), got [{'seq': '0', 'of_digits': '40', 'lower': '...'}, ...]

## Steps to Reproduce
Create a log group, plant the events each check describes, then run via StartQuery/GetQueryResults: (1) "fields seq, bin(1h), datefloor(@timestamp, 1h)"; (2) "fields dateceil(fromMillis(0), 1h)"; (3) "fields ispresent(nul), ispresent(blank)" over an event whose fields are null and ''; (4) "fields label, isValidIp(src) as ok | sort label asc" over the notation table; (5) parse @message into path, then parse path again into version/user; (6) "fields toMillis(digits)" over a numeric non-timestamp field. Each returns the wrong cells shown under Evidence.
