Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Commit: d36d72c75eb066a862faa89d8c121d8d3173d976

# The two stages that read one AvailabilityZone disagree on case, so a request naming the instance's own zone in another case is refused as invalid

_Filed: 2026-12-08T04:01:21Z_
_Operation: SendSSHPublicKey | Class: validation_

> _Note: this issue was identified against the code base at commit `d36d72c75eb066a862faa89d8c121d8d3173d976`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SendSSHPublicKey` reads the caller's `AvailabilityZone` twice, and the two readings normalise case differently.

Stage one (src/ops/send_ssh_public_key.rs:260-271) asks whether the value NAMES a zone at all, through `crate::state::unrecognized_zone_message`, which delegates to `::service_common::aws_availability_zones::is_availability_zone`. That function is explicitly and deliberately CASE-INSENSITIVE: it matches the Region part with `eq_ignore_ascii_case` and the zone letter with `eq_ignore_ascii_case`, and its own suite pins `("US-WEST-2A", true)`. So `AvailabilityZone: "US-EAST-1A"` passes stage one — this service has just read it as naming the zone `us-east-1a` of Region `us-east-1`.

Stage two (src/ops/send_ssh_public_key.rs:379-392) compares the very same value with the instance's zone using a raw `!=` on the two strings. For an instance EC2 (or the fallback registry) reports in `us-east-1a`, `"US-EAST-1A" != "us-east-1a"` holds, so the push is refused with `InvalidArgsException` and no key is stored — even though the zone the caller named IS the instance's zone by this service's own reading of zone names one line earlier. The refusal message makes the contradiction visible on the wire: "AvailabilityZone US-EAST-1A is not the Availability Zone of instance i-..., which was launched in us-east-1a".

The member's modelled `@pattern` admits the input: `^(\w+-){2,3}\d+\w+$` with `\w` covering `A-Z`, and `@length 6..32` admits a 10-character name, so the boundary validator hands `"US-EAST-1A"` to the handler and the handler alone decides it.

This is NOT the already-open empty-zone defect (open issue 20261129T125611Z, `SendSSHPublicKey` / wrong-behavior), which is about `ec2.rs` substituting the empty string for an instance EC2 reports with no `Placement`: there the stored zone is unestablished; here the stored zone is correct and the caller's own spelling of it is what is rejected, by a comparison that skips the case normalisation the crate's own zone reader applies.

## Evidence

Stage one — the case-insensitive reading, services/service-com-amazonaws-ec2instanceconnect-awsec2instanceconnectservice/src/ops/send_ssh_public_key.rs:255-271:
```
        // The `AvailabilityZone` the caller named, when it names one, must NAME a zone: a
        // zone name is `<region><letter>`, so whether it names a zone at all is decided from
        // the REQUEST alone, like the OS user's pattern above...
        if let Some(message) = input
            .availability_zone
            .as_deref()
            .and_then(crate::state::unrecognized_zone_message)
```
which is src/state.rs:250-256:
```
pub fn unrecognized_zone_message(zone: &str) -> Option<String> {
    if ::service_common::aws_availability_zones::is_availability_zone(zone) {
        None
```
and the helper it calls, services/common/src/aws_availability_zones.rs:51-63:
```
/// Whether `zone` NAMES an Availability Zone that exists: the Region its name begins with
/// publishes a zone with that letter.
...
/// that is not of that form at all — names no zone. Matching is case-insensitive, as a
/// Region name read off a credential scope is.
pub fn is_availability_zone(zone: &str) -> bool {
    split_zone(zone).is_some_and(|(region, letter)| {
        zone_letters(region)
            .iter()
            .any(|published| published.eq_ignore_ascii_case(letter))
    })
}
```
with the Region half likewise case-insensitive, services/common/src/aws_availability_zones.rs:124-130:
```
pub fn zone_letters(region: &str) -> &'static [&'static str] {
    ZONE_LETTERS
        .iter()
        .find(|(named, _)| named.eq_ignore_ascii_case(region))
```
and pinned by that crate's own suite, services/common/src/aws_availability_zones.rs:171-175 and :197:
```
        assert_eq!(
            zone_letters("US-WEST-2"),
            zone_letters("us-west-2"),
            "a Region read off a credential scope matches whatever its case"
        );
```
```
            ("US-WEST-2A", true),
```

Stage two — the case-SENSITIVE reading of the same value, src/ops/send_ssh_public_key.rs:379-392:
```
        if let Some(zone) = input.availability_zone.as_deref() {
            if zone != instance.availability_zone {
                return Err(SendSSHPublicKeyErrorModeled::InvalidArgsException(
                    InvalidArgsException {
                        message: Some(format!(
                            "AvailabilityZone {zone} is not the Availability Zone of instance \
                             {}, which was launched in {}",
                            instance.instance_id, instance.availability_zone
```

That the input is model-allowed — the member's own constraints, OPERATIONS.md:35: "`AvailabilityZone` (string, len 6..32, pattern ^(\w+-){2,3}\d+\w+$)" (`\w` includes `A-Z`; `smithy_query(query="shape",shape="AvailabilityZone")` reports the same pattern).

Test coverage: no row covers a case-shifted zone, and the table's own comment claims otherwise — tests/all/instance_connect_key_push.rs:351-365:
```
    // (zone the instance was launched in, zone the request names, does it succeed)
    // The zone names span the forms the modelled `AvailabilityZone` pattern
    // (^(\w+-){2,3}\d+\w+$) admits, including a three-segment partition name.
    let rows = [
        ("us-east-1a", None, true),
        ("us-east-1a", Some("us-east-1a"), true),
        ("us-east-1a", Some("us-east-1b"), false),
```
every requested zone there is lowercase, so the pattern form the helper deliberately accepts case-insensitively is untested; tests/all/error_status_and_input_constraints.rs:1096-1114 (`an_availability_zone_that_names_a_zone_is_compared_with_the_instances_own`) is likewise all-lowercase. No comment in the crate justifies comparing case-sensitively after reading the name case-insensitively.

## Steps to Reproduce

1. Read src/ops/send_ssh_public_key.rs:260-271 and follow `crate::state::unrecognized_zone_message` (src/state.rs:250-256) into `::service_common::aws_availability_zones::is_availability_zone` (services/common/src/aws_availability_zones.rs:58-63): the check is case-insensitive on both the Region part and the zone letter, as its doc states and its test row `("US-WEST-2A", true)` pins.
2. Read src/ops/send_ssh_public_key.rs:379-392: the same `input.availability_zone` is then compared with `instance.availability_zone` by raw string `!=`.
3. Register (or have EC2 report) a running instance in `us-east-1a`, then call `SendSSHPublicKey` with `InstanceId` = that instance, a valid `InstanceOSUser` and `SSHPublicKey`, and `AvailabilityZone` = `"US-EAST-1A"` — a value the modelled `@length 6..32` and `@pattern ^(\w+-){2,3}\d+\w+$` both admit (OPERATIONS.md:35), so it reaches the handler.
4. Stage one passes (the value names the zone `us-east-1a`), then stage two refuses: HTTP 400 `InvalidArgsException` with "AvailabilityZone US-EAST-1A is not the Availability Zone of instance i-..., which was launched in us-east-1a", and `pushed_keys` stays empty — the push is refused for naming the instance's own zone.
5. Confirm no test pins this: tests/all/instance_connect_key_push.rs:354-365 and tests/all/error_status_and_input_constraints.rs:1096-1114 name only lowercase zones, although the first table's comment claims to span "the forms the modelled `AvailabilityZone` pattern (^(\w+-){2,3}\d+\w+$) admits".
