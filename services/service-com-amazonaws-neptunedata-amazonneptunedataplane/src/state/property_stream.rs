// SPDX-License-Identifier: CC0-1.0

//! A bounded, in-memory PG_JSON journal. A transaction reports the net effect of
//! one committed openCypher statement. Intermediate changes in one statement
//! are coalesced. The current embedded endpoint has only one graph per engine.

use super::{json_to_document, PropertyGraph, QueryFailure};
use crate::ops::types::{
    GetPropertygraphStreamInput as Input, GetPropertygraphStreamOutput as Output,
    PropertygraphData as Data, PropertygraphRecord as Record,
};
use serde_json::{json, Value};
use service_common::graph_db_clusters::GraphStreamSource as Source;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

// Local capacity guard. Refuse excess writes atomically instead of truncating history.
const MAX_BYTES: usize = 8 * 1024 * 1024;
const DAY: i64 = 86_400_000;

#[derive(Debug)]
struct Transaction {
    number: i64,
    time: i64,
    bytes: usize,
    events: Vec<Record>,
}

#[derive(Default, Debug)]
pub(crate) struct Journal {
    source: Option<Source>,
    history: VecDeque<Transaction>,
    bytes: usize,
    latest: i64,
    mixed: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReadError {
    Disabled,
    Invalid,
    Expired,
    Missing,
}

fn millis(time: SystemTime) -> i64 {
    i64::try_from(
        time.duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(i64::MAX)
}

fn cursor(commit: i64, op: usize) -> HashMap<String, String> {
    HashMap::from([
        ("commitNum".into(), commit.to_string()),
        ("opNum".into(), op.to_string()),
    ])
}

impl Transaction {
    fn push(
        &mut self,
        op: &str,
        id: &str,
        kind: &str,
        key: &str,
        value: &Value,
        endpoints: Option<(&str, &str)>,
    ) -> Result<(), QueryFailure> {
        let data_type = match value {
            Value::String(_) => "String",
            Value::Bool(_) => "Boolean",
            Value::Number(n) if n.is_i64() => "Long",
            Value::Number(n) if n.is_f64() => "Double",
            _ => {
                return Err(QueryFailure::Unsupported {
                    clause: "non-scalar property in PG_JSON",
                })
            }
        };
        let value = json!({"dataType": data_type, "value": value});
        let (from, to) = match endpoints {
            Some((from, to)) => (Some(from.to_owned()), Some(to.to_owned())),
            None => (None, None),
        };
        // Account for escaped strings, the envelope and per-record allocation.
        self.bytes += 768 + json!([id, key, value, from, to]).to_string().len();
        if self.bytes > MAX_BYTES {
            return Err(QueryFailure::Refused(
                "Property stream transaction exceeds local capacity".into(),
            ));
        }
        self.events.push(Record {
            commit_timestamp_in_millis: self.time,
            event_id: cursor(self.number, self.events.len() + 1),
            op: op.into(),
            is_last_op: None,
            data: Data {
                id: id.into(),
                r#type: kind.into(),
                key: key.into(),
                value: json_to_document(&value),
                from,
                to,
            },
        });
        Ok(())
    }

    fn properties(
        &mut self,
        op: &str,
        id: &str,
        kind: &str,
        properties: &BTreeMap<String, Value>,
        other: Option<&BTreeMap<String, Value>>,
    ) -> Result<(), QueryFailure> {
        for (key, value) in properties {
            if other.and_then(|m| m.get(key)) != Some(value) {
                self.push(op, id, kind, key, value, None)?;
            }
        }
        Ok(())
    }

    fn vertices(
        &mut self,
        graph: &PropertyGraph,
        other: &PropertyGraph,
        op: &str,
    ) -> Result<(), QueryFailure> {
        for id in graph.node_ids() {
            let Some(node) = graph.node(&id) else {
                continue;
            };
            let peer = other.node(&id);
            if op == "REMOVE" {
                self.properties(op, &id, "vp", &node.properties, peer.map(|p| &p.properties))?;
            }
            for label in &node.labels {
                if !peer.is_some_and(|p| p.labels.contains(label)) {
                    self.push(op, &id, "vl", "label", &json!(label), None)?;
                }
            }
            if op == "ADD" {
                self.properties(op, &id, "vp", &node.properties, peer.map(|p| &p.properties))?;
            }
        }
        Ok(())
    }

    fn edges(
        &mut self,
        graph: &PropertyGraph,
        other: &PropertyGraph,
        op: &str,
    ) -> Result<(), QueryFailure> {
        for id in graph.relationship_ids() {
            let Some(edge) = graph.relationship(&id) else {
                continue;
            };
            let peer = other.relationship(&id).filter(|p| {
                p.from_node == edge.from_node
                    && p.to_node == edge.to_node
                    && p.rel_type == edge.rel_type
            });
            if op == "REMOVE" {
                self.properties(op, &id, "ep", &edge.properties, peer.map(|p| &p.properties))?;
            }
            if peer.is_none() {
                self.push(
                    op,
                    &id,
                    "e",
                    "label",
                    &json!(edge.rel_type),
                    Some((&edge.from_node, &edge.to_node)),
                )?;
            }
            if op == "ADD" {
                self.properties(op, &id, "ep", &edge.properties, peer.map(|p| &p.properties))?;
            }
        }
        Ok(())
    }
}

impl Journal {
    fn prune(&mut self, now: i64, days: u8) {
        let cutoff = now - i64::from(days) * DAY;
        while self.history.front().is_some_and(|t| t.time <= cutoff) {
            if let Some(t) = self.history.pop_front() {
                self.bytes -= t.bytes;
            }
        }
    }

    pub(crate) fn append(
        &mut self,
        source: Option<Source>,
        old: &PropertyGraph,
        new: &PropertyGraph,
        now: SystemTime,
    ) -> Result<(), QueryFailure> {
        // An existing graph without a unique binding cannot be attributed retroactively.
        if self.source.is_some() && self.source != source {
            self.mixed = true;
        }
        if self.source.is_none()
            && source.is_some()
            && (old.node_count() > 0 || old.relationship_count() > 0)
        {
            self.mixed = true;
        }
        let Some(source) = source.filter(|_| !self.mixed) else {
            return Ok(());
        };
        let time = millis(now);
        self.prune(time, source.days);
        let mut tx = Transaction {
            number: self.latest + 1,
            bytes: 0,
            events: Vec::new(),
            time,
        };
        tx.edges(old, new, "REMOVE")?;
        tx.vertices(old, new, "REMOVE")?;
        tx.vertices(new, old, "ADD")?;
        tx.edges(new, old, "ADD")?;
        if self.bytes + tx.bytes > MAX_BYTES {
            return Err(QueryFailure::Refused(
                "Property stream exceeds local capacity".into(),
            ));
        }
        self.source = Some(source);
        if let Some(last) = tx.events.last_mut() {
            last.is_last_op = Some(true);
            self.latest = tx.number;
            self.bytes += tx.bytes;
            self.history.push_back(tx);
        }
        Ok(())
    }

    pub(crate) fn available(&self, source: Option<&Source>) -> bool {
        source.is_some() && !self.mixed && (self.source.is_none() || self.source.as_ref() == source)
    }

    pub(crate) fn read(
        &mut self,
        source: Option<&Source>,
        input: &Input,
        now: SystemTime,
    ) -> Result<Output, ReadError> {
        let Some(source) = source else {
            return Err(ReadError::Disabled);
        };
        if !self.available(Some(source)) {
            return Err(ReadError::Disabled);
        }
        self.prune(millis(now), source.days);
        let limit = input.limit.unwrap_or(10);
        if !(1..=100_000).contains(&limit) {
            return Err(ReadError::Invalid);
        }
        let (number, skip) = match input.iterator_type.as_deref().unwrap_or("TRIM_HORIZON") {
            "TRIM_HORIZON" => (0, 0),
            "LATEST" => {
                let t = self.history.back().ok_or(ReadError::Missing)?;
                (t.number, t.events.len() - 1)
            }
            mode @ ("AT_SEQUENCE_NUMBER" | "AFTER_SEQUENCE_NUMBER") => {
                let commit = input.commit_num.ok_or(ReadError::Invalid)?;
                let op = input.op_num.unwrap_or(1);
                if commit < 1 || op < 1 {
                    return Err(ReadError::Invalid);
                }
                let op = usize::try_from(op).map_err(|_| ReadError::Invalid)?;
                let Some(t) = self.history.iter().find(|t| t.number == commit) else {
                    return Err(if commit <= self.latest {
                        ReadError::Expired
                    } else {
                        ReadError::Missing
                    });
                };
                if op > t.events.len() {
                    return Err(ReadError::Missing);
                }
                (commit, op - usize::from(mode == "AT_SEQUENCE_NUMBER"))
            }
            _ => return Err(ReadError::Invalid),
        };
        let records: Vec<_> = self
            .history
            .iter()
            .filter(|t| t.number >= number)
            .flat_map(|t| t.events.iter())
            .skip(skip)
            .take(limit as usize)
            .cloned()
            .collect();
        let last = records.last().ok_or(ReadError::Missing)?;
        Ok(Output {
            last_event_id: last.event_id.clone(),
            last_trx_timestamp_in_millis: last.commit_timestamp_in_millis,
            format: "PG_JSON".into(),
            total_records: records.len() as i32,
            records,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn writer() -> Source {
        Source {
            resource_id: "first".into(),
            days: 14,
        }
    }

    fn change(
        j: &mut Journal,
        g: &mut PropertyGraph,
        text: &str,
        time: SystemTime,
    ) -> Result<Vec<Value>, QueryFailure> {
        crate::state::run_with_commit(
            g,
            text,
            BTreeMap::new(),
            Instant::now() + Duration::from_secs(2),
            |old, new| j.append(Some(writer()), old, new, time),
        )
    }

    fn position(kind: &str, commit: i64, op: i64) -> Input {
        Input {
            iterator_type: Some(kind.into()),
            commit_num: Some(commit),
            op_num: Some(op),
            ..Default::default()
        }
    }

    const ADD: &str = "CREATE (p:Record {marker:'alpha'}) RETURN p.marker AS marker";

    #[test]
    fn replay_follows_committed_changes_only() {
        let now = UNIX_EPOCH;
        let (mut j, mut g) = (Journal::default(), PropertyGraph::default());
        let owner = writer();
        let s = Some(&owner);
        assert_eq!(
            j.read(s, &Input::default(), now).unwrap_err(),
            ReadError::Missing
        );
        change(&mut j, &mut g, ADD, now).unwrap();
        assert!(change(&mut j, &mut g, "CREATE (p:Invalid) RETURN missing", now).is_err());
        change(&mut j, &mut g, "MATCH (p:Record) RETURN p.marker", now).unwrap();
        change(
            &mut j,
            &mut g,
            "MATCH (p:Record) SET p.marker = 'beta' RETURN p.marker",
            now,
        )
        .unwrap();
        assert_eq!(g.node_count(), 1);
        let all = j.read(s, &Input::default(), now).unwrap();
        assert_eq!(all.total_records, 4);
        assert_eq!(all.last_event_id, cursor(2, 2));
        let records = &all.records;
        assert_eq!(records[0].data.r#type, "vl");
        assert_eq!(records[1].data.r#type, "vp");
        assert_eq!(
            records[1].data.value,
            json_to_document(&json!({"value":"alpha","dataType":"String"}))
        );
        assert_eq!(records[2].op, "REMOVE");
        assert_eq!(records[2].data.value, records[1].data.value);
        assert_eq!(records[3].op, "ADD");
        assert_eq!(records[3].data.id, records[0].data.id);
        for (i, r) in records.iter().enumerate() {
            assert_eq!(r.is_last_op, (i % 2 == 1).then_some(true));
        }
        let mut page = position("TRIM_HORIZON", 99, 99);
        page.limit = Some(1);
        assert_eq!(j.read(s, &page, now).unwrap().last_event_id, cursor(1, 1));
        assert_eq!(
            j.read(s, &position("AT_SEQUENCE_NUMBER", 1, 2), now)
                .unwrap()
                .total_records,
            3
        );
        assert_eq!(
            j.read(s, &position("AFTER_SEQUENCE_NUMBER", 1, 2), now)
                .unwrap()
                .total_records,
            2
        );
        assert_eq!(
            j.read(s, &position("LATEST", 0, 0), now)
                .unwrap()
                .total_records,
            1
        );
        assert_eq!(
            j.read(s, &position("AFTER_SEQUENCE_NUMBER", 2, 2), now)
                .unwrap_err(),
            ReadError::Missing
        );
        assert_eq!(
            j.read(s, &position("AT_SEQUENCE_NUMBER", 1, 0), now)
                .unwrap_err(),
            ReadError::Invalid
        );
        assert_eq!(
            j.read(s, &position("AT_SEQUENCE_NUMBER", 1, 3), now)
                .unwrap_err(),
            ReadError::Missing
        );
    }

    #[test]
    fn explicit_clock_expires_whole_transactions_without_reusing_ids() {
        let (mut j, mut g) = (Journal::default(), PropertyGraph::default());
        let now = UNIX_EPOCH + Duration::from_secs(4);
        let s = writer();
        let day = Duration::from_secs(86_400);
        change(&mut j, &mut g, ADD, now).unwrap();
        change(&mut j, &mut g, ADD, now + day).unwrap();
        let at = position("AT_SEQUENCE_NUMBER", 1, 1);
        assert_eq!(
            j.read(Some(&s), &at, now + day * 14 - Duration::from_millis(1))
                .unwrap()
                .total_records,
            4
        );
        assert_eq!(
            j.read(Some(&s), &at, now + day * 14).unwrap_err(),
            ReadError::Expired
        );
        assert_eq!(
            j.read(Some(&s), &Input::default(), now + day * 14)
                .unwrap()
                .total_records,
            2
        );
        change(&mut j, &mut g, ADD, now + day * 16).unwrap();
        assert_eq!(
            j.read(Some(&s), &Input::default(), now + day * 16)
                .unwrap()
                .last_event_id,
            cursor(3, 2)
        );
    }

    #[test]
    fn no_reassignment_of_existing_or_ambiguous_data() {
        let (mut j, mut g) = (Journal::default(), PropertyGraph::default());
        change(&mut j, &mut g, ADD, UNIX_EPOCH).unwrap();
        let next = Source {
            resource_id: "second".into(),
            ..writer()
        };
        for s in [None, Some(&next)] {
            assert_eq!(
                j.read(s, &Input::default(), UNIX_EPOCH).unwrap_err(),
                ReadError::Disabled
            );
        }
        let mut fresh = Journal::default();
        change(&mut fresh, &mut g, ADD, UNIX_EPOCH).unwrap();
        assert!(!fresh.available(Some(&writer())));
    }

    #[test]
    fn capacity_refusal_rolls_back_both_graph_and_log() {
        let mut j = Journal {
            bytes: MAX_BYTES,
            ..Default::default()
        };
        let mut g = PropertyGraph::default();
        assert!(change(&mut j, &mut g, ADD, UNIX_EPOCH).is_err());
        assert_eq!(g.node_count(), 0);
        assert_eq!(j.latest, 0);
        assert!(j.history.is_empty());
    }

    #[test]
    fn relationships_retain_their_endpoints_on_removal() {
        let empty = PropertyGraph::default();
        let mut g = empty.clone();
        let mut j = Journal::default();
        for id in ["a", "b"] {
            g.insert_node(Some(id.into()), vec!["Item".into()], BTreeMap::new())
                .unwrap();
        }
        g.insert_relationship(
            Some("link".into()),
            "NEXT".into(),
            "a",
            "b",
            BTreeMap::new(),
        )
        .unwrap();
        j.append(Some(writer()), &empty, &g, UNIX_EPOCH).unwrap();
        j.append(Some(writer()), &g, &empty, UNIX_EPOCH).unwrap();
        let page = j
            .read(Some(&writer()), &Input::default(), UNIX_EPOCH)
            .unwrap();
        assert_eq!(page.total_records, 6);
        for i in [2, 3] {
            let e = &page.records[i].data;
            assert_eq!(e.id, "link");
            assert_eq!(e.r#type, "e");
            assert_eq!(e.from.as_deref(), Some("a"));
            assert_eq!(e.to.as_deref(), Some("b"));
        }
    }
}
