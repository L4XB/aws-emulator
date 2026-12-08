// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the rule that a derived name keeps the identifier it is derived
//! from.
//!
//! A Slack workspace's recorded `teamName` is derived from the `teamId` that identifies
//! the workspace, so the identifier is what tells one name from another: it goes into the
//! name WHOLE, character for character, and fitting the name inside the modelled
//! `teamName` maximum never shortens, trims or rewrites it. Only the added,
//! non-identifying text gives way, and it gives way as a whole — so distinct `teamId`s
//! keep distinct `teamName`s, on the registration's own reply and on every later listing.
//!
//! The rows differ along what that rule generalises over: the `teamId`'s length (both
//! published `len 1..256` bounds, and the lengths on either side of the point where the
//! added text stops fitting), its charset (ASCII, multi-byte, and the NEXT LINE character
//! U+0085, which the modelled `pattern ^\S+$` admits — `\s` of ECMA-262 does not hold it —
//! but which Rust's own `char::is_whitespace` does trim), and where in the id those
//! characters sit (inside it, and one or two of them at its very end, where the added text
//! used to be clipped). The recorded `T012ABCDEFG` case is one row of many.
//!
//! Every assertion goes over the wire through the production router, reusing the harness
//! in [`crate::slack_channel_configurations`] and the checked name readers in
//! [`crate::slack_workspace_team_name`]: only the HTTP status and the JSON body are
//! inspected.

use service_com_amazonaws_supportapp_supportapp::state::{
    derived_slack_workspace_name, MAX_SLACK_WORKSPACE_CONFIGURATIONS, MAX_TEAM_NAME_LEN,
};

use crate::slack_channel_configurations::Emulator;
use crate::slack_workspace_configurations::{list_workspaces, reported};
use crate::slack_workspace_team_name::{assert_modelled, listed_name, registered_name};

/// The NEXT LINE character, which `teamId`'s modelled `pattern ^\S+$` admits — ECMA-262
/// `\s` is TAB, LF, VT, FF, CR, SP, NBSP, ZWNBSP, the Space_Separator category and the
/// line terminators, and U+0085 is in none of them — while Rust's `char::is_whitespace`,
/// the Unicode `White_Space` property, holds it
/// (`smithy_query(query="shape", shape="teamId")`).
const NEXT_LINE: char = '\u{0085}';

/// Team ids spanning the rule: length, charset, and where the characters Rust would trim
/// but the model admits sit in the id.
fn team_ids() -> Vec<(String, String)> {
    let mut rows = vec![
        // The recorded case: one row of many.
        ("the recorded team id".to_string(), "T012ABCDEFG".to_string()),
        ("the shortest legal team id".to_string(), "T".to_string()),
        (
            "multi-byte characters".to_string(),
            "T-Ünïcødé-漢字".to_string(),
        ),
        (
            "an admitted NEXT LINE inside the id".to_string(),
            format!("T012{NEXT_LINE}ABCDEFG"),
        ),
        (
            "an admitted NEXT LINE at the end of the id".to_string(),
            format!("T012ABCDEFG{NEXT_LINE}"),
        ),
        (
            "two admitted NEXT LINEs at the end of the id".to_string(),
            format!("T012ABCDEFG{NEXT_LINE}{NEXT_LINE}"),
        ),
        (
            "multi-byte characters ending in an admitted NEXT LINE".to_string(),
            format!("T-Ünïcødé-漢字{NEXT_LINE}"),
        ),
    ];
    // Lengths around the point where the added text stops fitting beside the id, and at
    // the published maximum — where the id's own last characters used to be clipped and
    // trimmed away. 240 and 241 straddle the room the added text needs; 255 and 256 are
    // the longest ids `len 1..256` allows.
    for length in [240, 241, MAX_TEAM_NAME_LEN - 1, MAX_TEAM_NAME_LEN] {
        rows.push((format!("an id of {length} characters"), "T".repeat(length)));
        rows.push((
            format!("an id of {length} characters ending in an admitted NEXT LINE"),
            format!("{}{NEXT_LINE}", "T".repeat(length - 1)),
        ));
        rows.push((
            format!("an id of {length} characters ending in two admitted NEXT LINEs"),
            format!("{}{NEXT_LINE}{NEXT_LINE}", "T".repeat(length - 2)),
        ));
    }
    rows
}

/// The text the service adds after the identifier, learned from the wire rather than
/// restated here: a short id leaves room for all of it, so whatever follows that id in
/// the reported name IS the added text.
///
/// It is checked to be text at all, and to be introduced by a space — which `teamId`'s
/// `pattern ^\S+$` forbids inside an id — so the rows below cannot be satisfied by a
/// service that reports every workspace by its bare id.
async fn added_text() -> String {
    let emulator = Emulator::new();
    let lead = "T";
    let name = registered_name(
        "the added text",
        &emulator.register_workspace(lead).await,
    );
    let added = name
        .strip_prefix(lead)
        .unwrap_or_else(|| {
            panic!("the name of workspace {lead:?} must start with its own id, got {name:?}")
        })
        .to_string();
    assert!(
        added.starts_with(' '),
        "expected the name of workspace {lead:?} to add text introduced by a space, which a \
         team id cannot carry, got {added:?}"
    );
    assert!(
        added.chars().count() > 1,
        "expected the name of workspace {lead:?} to add text after that space, got {added:?}"
    );
    added
}

/// What the rule says the workspace `team_id` is named: the id itself, whole, followed by
/// all of `added` when both fit inside the modelled maximum together and by nothing at
/// all when they do not.
fn expected_name(team_id: &str, added: &str) -> String {
    if team_id.chars().count() + added.chars().count() <= MAX_TEAM_NAME_LEN {
        format!("{team_id}{added}")
    } else {
        team_id.to_string()
    }
}

#[tokio::test]
async fn a_reported_name_carries_the_whole_team_id_and_all_or_none_of_the_added_text() {
    let added = added_text().await;
    for (case, team_id) in team_ids() {
        let case = case.as_str();
        let emulator = Emulator::new();
        let registered = registered_name(case, &emulator.register_workspace(&team_id).await);

        let rest = registered.strip_prefix(team_id.as_str()).unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the name to carry the whole team id {team_id:?}, got \
                 {registered:?}"
            )
        });
        assert!(
            rest.is_empty() || rest == added,
            "case {case:?}: expected the added text {added:?} whole or not at all after the \
             team id, got {rest:?}"
        );
        assert_eq!(
            registered,
            expected_name(&team_id, &added),
            "case {case:?}: expected teamName {:?}, got {registered:?}",
            expected_name(&team_id, &added)
        );

        // The listing reports the record the registration wrote, so the stored name keeps
        // the id too — the clip and the trim are not re-applied on the way out.
        let listed = listed_name(case, &reported(&list_workspaces(&emulator, None).await), &team_id);
        assert_eq!(
            listed, registered,
            "case {case:?}: the listing reported teamName {listed:?} where the registration \
             reported {registered:?}"
        );
    }
}

#[tokio::test]
async fn workspaces_that_differ_only_in_their_last_characters_are_named_apart() {
    // One account, so the registry reports every row of this table side by side; there are
    // exactly as many rows as the documented workspace quota. Each pair of ids differs
    // only at its very end — where a name derived by clipping and trimming lost them.
    let ids = vec![
        format!("{}{NEXT_LINE}", "T".repeat(MAX_TEAM_NAME_LEN - 2)),
        format!("{}{NEXT_LINE}{NEXT_LINE}", "T".repeat(MAX_TEAM_NAME_LEN - 2)),
        "T".repeat(MAX_TEAM_NAME_LEN - 1),
        "T".repeat(MAX_TEAM_NAME_LEN),
        format!("{}{NEXT_LINE}", "T".repeat(MAX_TEAM_NAME_LEN - 1)),
    ];
    assert_eq!(
        ids.len(),
        MAX_SLACK_WORKSPACE_CONFIGURATIONS,
        "the table must fit the account's workspace quota"
    );

    let emulator = Emulator::new();
    let mut registered = Vec::new();
    for team_id in &ids {
        let case = format!("{} characters", team_id.chars().count());
        let name = registered_name(&case, &emulator.register_workspace(team_id).await);
        registered.push((team_id.clone(), name));
    }

    let records = reported(&list_workspaces(&emulator, None).await);
    for (team_id, name) in &registered {
        let case = format!("{} characters", team_id.chars().count());
        let listed = listed_name(&case, &records, team_id);
        assert_eq!(
            &listed, name,
            "case {case:?}: expected the listing to report teamName {name:?}, got {listed:?}"
        );
        let clashes: Vec<&String> = registered
            .iter()
            .filter(|(other_id, other_name)| other_id != team_id && other_name == name)
            .map(|(other_id, _)| other_id)
            .collect();
        assert!(
            clashes.is_empty(),
            "case {case:?}: expected workspace {team_id:?} to have a name of its own, but \
             {name:?} is also reported for {} other workspace(s) of {:?} characters",
            clashes.len(),
            clashes.iter().map(|id| id.chars().count()).collect::<Vec<_>>()
        );
    }
}

#[tokio::test]
async fn the_derivation_is_one_to_one_over_every_legal_team_id_length() {
    // The invariant over the whole published length range, which one account cannot show
    // on the wire (its registry holds MAX_SLACK_WORKSPACE_CONFIGURATIONS workspaces): for
    // every legal length, in both the all-ASCII form and the forms ending in the admitted
    // characters Rust would trim, the derived name carries its id whole and no two ids
    // share a name.
    let mut names = std::collections::HashMap::new();
    for length in 1..=MAX_TEAM_NAME_LEN {
        let mut ids = vec!["T".repeat(length)];
        if length >= 2 {
            ids.push(format!("{}{NEXT_LINE}", "T".repeat(length - 1)));
        }
        if length >= 3 {
            ids.push(format!("{}{NEXT_LINE}{NEXT_LINE}", "T".repeat(length - 2)));
        }
        for team_id in ids {
            let name = derived_slack_workspace_name(&team_id);
            let case = format!("{length} characters, ending in {:?}", team_id.chars().next_back());
            assert_modelled(&case, &name);
            assert!(
                name.starts_with(&team_id),
                "case {case:?}: expected the name to carry the whole team id, got {name:?}"
            );
            if let Some(other) = names.insert(name.clone(), team_id.clone()) {
                panic!(
                    "case {case:?}: expected a name of its own, but {name:?} is also the name of \
                     an id of {} characters ending in {:?}",
                    other.chars().count(),
                    other.chars().next_back()
                );
            }
        }
    }
}
