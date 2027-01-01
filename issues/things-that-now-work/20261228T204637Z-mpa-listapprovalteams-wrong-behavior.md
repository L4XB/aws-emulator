Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 077c3c83af23954b5857d5a6ec019a6bd05f02b5

# The date-time serialization rule's census of "every timestamp member of every shape of this service" omits PendingUpdate$UpdateInitiationTime, which GetApprovalTeam reports

_Filed: 2026-12-28T20:46:37Z_
_Operation: ListApprovalTeams | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `077c3c83af23954b5857d5a6ec019a6bd05f02b5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service/iso_timestamps.rs` is the one place this service states how a timestamp goes onto the wire, and the seam it installs (`override_protocol`) renders the modelled success body of EVERY operation of this crate — `ListApprovalTeams`' `CreationTime` included. Its header argues the rule is service-wide by enumerating the members it covers: "so every timestamp member of every shape of this service targets it: a team's `CreationTime` and `LastUpdateTime`, an approver's `ResponseTime` and `LastActivityTime`, an identity source's `CreationTime`, a session's `InitiationTime` / `ExpirationTime` / `CompletionTime`, a deletion's `DeletionStartTime` / `DeletionCompletionTime`, and a policy version's `CreationTime` / `LastUpdatedTime`".

That list is ten member names. The model declares eleven: `PendingUpdate$UpdateInitiationTime` also targets `com.amazonaws.mpa#IsoTimestamp` with `@timestampFormat("date-time")`, and `GetApprovalTeam` reports it for a team whose approvers have been asked to approve a change. The crate's own sibling census — the `DATE_TIME_MEMBERS` table the ISO-timestamp suite drives every reader with — holds all eleven and names `UpdateInitiationTime` explicitly, so the crate states the same census twice and the two disagree by exactly that member.

Nothing behavioural follows: `IsoTimestampSerializer::write_timestamp` rewrites every timestamp LEAF and re-enters the wrapper for nested structures, so the `PendingUpdate` block's instant is already written as date-time text. The defect is that the module that owns the rule under-counts the members it governs, so a maintainer reading it cannot tell whether a `PendingUpdate` timestamp is in scope — and the "exactly ONE timestamp shape, therefore every member" argument is stated over a list that is not every member.

## Evidence

The census, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/service/iso_timestamps.rs:11-21`:
```
//! The rule is the whole service's, not one shape's. This model declares exactly ONE
//! timestamp shape, `com.amazonaws.mpa#IsoTimestamp`, and it carries
//! `@timestampFormat("date-time")`
//! (`smithy_query(query="shape",shape="IsoTimestamp", …)`),
//! so every timestamp member of every shape of this service targets it: a team's
//! `CreationTime` and `LastUpdateTime`, an approver's `ResponseTime` and
//! `LastActivityTime`, an identity source's `CreationTime`, a session's
//! `InitiationTime` / `ExpirationTime` / `CompletionTime`, a deletion's
//! `DeletionStartTime` / `DeletionCompletionTime`, and a policy version's
//! `CreationTime` / `LastUpdatedTime`.
```

The model member it omits (`smithy_query(query="shape",shape="PendingUpdate")`):
```
"UpdateInitiationTime": {"target": "IsoTimestamp", "timestampFormat": "date-time", "type": "timestamp",
 "doc": "<p>Timestamp when the update request was initiated.</p>"}
```

The other side — the crate's own census of the same set, `tests/all/published_catalog_and_iso_timestamps.rs:52-72`, which names eleven members including the omitted one at line 71:
```
/// Every member name this model gives a `date-time` timestamp. Taken from the model, not
/// from this suite's opinion: `IsoTimestamp` is the one timestamp shape it declares and it
/// carries `@timestampFormat("date-time")`, and these are the members that target it
/// (`smithy_query(query="shape",shape="GetApprovalTeamResponse,…,PendingUpdate,…")`).
const DATE_TIME_MEMBERS: &[&str] = &[
    "CompletionTime", "CreationTime", "DeletionCompletionTime", "DeletionStartTime",
    "ExpirationTime", "InitiationTime", "LastActivityTime", "LastUpdateTime",
    "LastUpdatedTime", "ResponseTime", "UpdateInitiationTime",
];
```

And the handler that reports it, `src/ops/get_approval_team.rs:318-320`:
```
                    update_initiation_time: Some(::aws_smithy_types::DateTime::from(
                        update.update_initiation_time,
                    )),
```
recorded at `src/state.rs:1588` (`update_initiation_time: now,`).

The seam covers it in CODE already, `src/service/iso_timestamps.rs:182-187` (every timestamp leaf, nested or not):
```
    fn write_timestamp(&mut self, schema: &Schema, value: &DateTime) -> Result<(), SerdeError> {
        match date_time_text(value) {
            Some(text) => self.inner.write_string(schema, &text),
```

Test coverage the fix must leave untouched: `tests/all/published_catalog_and_iso_timestamps.rs` walks every reader's document and asserts the RFC 3339 form of each member it finds, and `tests/all/pending_team_update.rs:355` asserts `waiting["PendingUpdate"].get("UpdateInitiationTime").is_some()`. A documentation correction changes no response and no assertion.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/service/iso_timestamps.rs:11-21` — the rule's census claims to name every timestamp member of every shape of this service, and lists ten member names.
2. Run `smithy_query(query="shape", shape="PendingUpdate")`: `UpdateInitiationTime` targets `IsoTimestamp` and carries `@timestampFormat("date-time")`, so it is an eleventh member the rule governs.
3. Grep the crate for `UpdateInitiationTime`: `tests/all/published_catalog_and_iso_timestamps.rs:71` lists it among the eleven `DATE_TIME_MEMBERS`, and `src/ops/get_approval_team.rs:318` reports it on every team carrying a requested version.
4. Compare the two censuses: the module that owns the rule names ten members, the suite that drives it names eleven.
