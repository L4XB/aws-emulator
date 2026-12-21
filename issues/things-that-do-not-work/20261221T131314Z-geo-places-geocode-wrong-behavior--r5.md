Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Commit: 5db253167561c46acd3cbe5622864d02cbec5197

# TimeZone.OffsetSeconds is reported negative, outside the modeled range the member declares

_Filed: 2026-12-21T13:13:14Z_
_Operation: Geocode | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `5db253167561c46acd3cbe5622864d02cbec5197`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`TimeZone$OffsetSeconds` is modeled with `@range(min: 0)` (target `DurationSeconds`), but the seeded catalog stores negative second offsets for every Western-Hemisphere zone and `time_zone_modeled` copies them straight into the response. Every result that reports a `TimeZone` for a US place therefore carries an `OffsetSeconds` value the service's own model declares out of range (-18000, -21600, -28800), which a constraint-validating client rejects. The sibling textual member `Offset` ("-05:00") stays inside its own modeled length, so only the numeric member diverges, and no comment or test in the crate states a reason for the divergence. This reaches every operation that reports a `TimeZone` (Geocode, GetPlace, ReverseGeocode, SearchNearby, SearchText, Suggest) through the one projection they share.

## Evidence

Model (smithy_query query="shape" shape="TimeZone"):
  "OffsetSeconds": {"target": "DurationSeconds", "range": {"min": 0}, "default": 0, "type": "long", "doc": "<p>The offset of the time zone from UTC, in seconds.</p>"}

Repo:
- `src/state.rs:4051-4057`: `/// A time zone as (name, offset, offset in seconds) …` `const EASTERN: (&str, &str, i64) = ("America/New_York", "-05:00", -18_000);` `const CENTRAL: … -21_600);` `const PACIFIC: … -28_800);`
- `src/state.rs:2419-2425`: `pub fn time_zone_modeled(&self) -> Option<TimeZone> { self.time_zone.as_ref().map(|zone| TimeZone { name: …, offset: Some(zone.offset.clone()), offset_seconds: zone.offset_seconds }) }` — the stored value is emitted unchanged.
- Contrast with how the crate treats every other modeled bound, e.g. `src/state.rs:322-324`: "The inclusive maximum of the modeled `DistanceMeters` range used by the result items' `Distance` member (`range 0..4294967295`)" with `distance_metres` clamping into it (`src/state.rs:635`).

No test mentions `OffsetSeconds` (grep over the crate finds it only in `src/state.rs:1857,2080,2084,2423` and `src/ops/types/shared_types.rs:178`), so nothing pins or justifies the negative value.

## Steps to Reproduce

1. POST /v2/geocode with {"QueryText": "Space Needle", "AdditionalFeatures": ["TimeZone"]}.
2. Read `ResultItems[0].TimeZone`.
3. Expected per the model: `OffsetSeconds` within `range(min: 0)`. Actual: `{"Name": "America/Los_Angeles", "Offset": "-08:00", "OffsetSeconds": -28800}`.
4. The same value appears via GET /v2/place/{PlaceId}?additional-features=TimeZone and in every other operation that reports a TimeZone.
