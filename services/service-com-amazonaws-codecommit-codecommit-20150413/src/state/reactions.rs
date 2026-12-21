// SPDX-License-Identifier: CC0-1.0

//! The emoji reactions a comment may hold: the catalog of what this service accepts,
//! the forms a request may name one by, and the form each reaction member of a
//! comment reports.
//!
//! One module for the whole concern, so the operation that records a reaction and
//! every read that reports one agree about which values are reactions at all, about
//! which reaction a value names, and about the form a caller reads its own back in.

use super::*;

/// How many distinct principals' reactions one comment holds before
/// `PutCommentReaction` refuses a new one.
///
/// CodeCommit documents the per-user half of this limit — "Reactions are limited
/// to one reaction per user for each individual comment ID" — and this is the
/// emulator's OWN bound on the number of such users, because the principal a
/// reaction is keyed by comes from the request's own credential and would
/// otherwise let one caller grow a comment's reaction map without end. A caller
/// already holding a reaction always gets to change it; it is only a new
/// principal past the cap that is refused, with the modelled
/// `ReactionLimitExceededException`.
pub const MAX_REACTIONS_PER_COMMENT: usize = 100;

/// One reaction CodeCommit accepts on a comment, in every form the API names it.
///
/// A reaction is REPORTED in three places, and not in the same form in each: as the
/// KEY a comment counts it under, which is the reaction's name; as the entry of the
/// asking caller's own `callerReactions`, which is the published form of what that
/// caller SENT ([`held_reaction_value`]); and as the three spellings of
/// `ReactionValueFormats`, which carries the graphic, the short code and the Unicode
/// codepoint (the first two are both typed `ReactionValue` by the model —
/// `smithy_query(query="shape",shape="ReactionCountsMap,CallerReactions")`). It is
/// ACCEPTED in ANY of those forms, so a row holds each reported spelling once and
/// lists beside them the further short codes a caller may send the same reaction as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reaction {
    /// The reaction's name, which is the key a comment's `reactionCounts` tallies
    /// every form of this reaction under, and the form a caller that named it BY
    /// NAME reads back.
    pub name: &'static str,
    /// The emoji short code this service reports the reaction under.
    pub short_code: &'static str,
    /// The Emoji Version 1.0 graphic of the reaction.
    pub emoji: &'static str,
    /// The further short codes that name this same reaction.
    pub aliases: &'static [&'static str],
}

impl Reaction {
    /// The Unicode codepoint for the reaction, as CodeCommit reports it: `U+` and
    /// the hexadecimal scalar value of the graphic's code point, at least four
    /// digits wide.
    pub fn unicode(&self) -> String {
        self.emoji
            .chars()
            .map(|point| format!("U+{:04X}", u32::from(point)))
            .collect::<Vec<String>>()
            .join(" ")
    }

    /// This reaction in the three forms the model reports it in, which is how
    /// every reader of a stored reaction renders one.
    pub fn formats(&self) -> ReactionValueFormats {
        ReactionValueFormats {
            emoji: Some(self.emoji.to_string()),
            short_code: Some(self.short_code.to_string()),
            unicode: Some(self.unicode()),
        }
    }

    /// Does `normalized` — a reaction value already reduced to the comparable
    /// form [`canonical_reaction`] reduces to — name this reaction? Every form
    /// the API publishes for a reaction names it: its name, its short code and
    /// the further short codes that spell the same reaction, its graphic, and
    /// its Unicode codepoint.
    fn named_by(&self, normalized: &str) -> bool {
        self.name.eq_ignore_ascii_case(normalized)
            || self.short_code == normalized
            || self.emoji == normalized
            || self.aliases.contains(&normalized)
            // Only a value spelled as a codepoint is rendered as one to compare.
            || (normalized.starts_with("u+") && self.unicode().eq_ignore_ascii_case(normalized))
    }
}

/// The emoji reactions CodeCommit accepts on a comment.
///
/// One row per reaction, in the order the catalog lists them, which is the order a
/// read of a comment's reactions reports them in. The catalog is the emoji
/// reaction table in the CodeCommit User Guide, which the model's `reactionValue`
/// documentation links to
/// (`smithy_query(query="doc",shape="PutCommentReactionInput",member="reactionValue")`).
///
/// It is the WHOLE of what the service accepts: a short code, a name or a graphic that
/// no row of this table names is refused as an unrecognized reaction value, however
/// familiar it is from other services — the rocket (`:rocket:`, U+1F680) is such a
/// value and is deliberately NOT a row. The last row is the opposite case: the service
/// is observed to accept that graphic and to report the reaction under the short code
/// below, so it is a reaction of the catalog however little the published table says
/// about it. A row is added only for a reaction the service is observed to accept, and
/// its forms are the ones that reaction is observed to be accepted by and reported
/// under.
pub const REACTION_TABLE: &[Reaction] = &[
    Reaction {
        name: "THUMBSUP",
        short_code: ":thumbsup:",
        emoji: "\u{1f44d}",
        aliases: &[":+1:"],
    },
    Reaction {
        name: "THUMBSDOWN",
        short_code: ":thumbsdown:",
        emoji: "\u{1f44e}",
        aliases: &[":-1:"],
    },
    Reaction {
        name: "SMILE",
        short_code: ":smile:",
        emoji: "\u{1f604}",
        aliases: &[],
    },
    Reaction {
        name: "CONFUSED",
        short_code: ":confused:",
        emoji: "\u{1f615}",
        aliases: &[],
    },
    Reaction {
        name: "EYES",
        short_code: ":eyes:",
        emoji: "\u{1f440}",
        aliases: &[],
    },
    Reaction {
        name: "HEART",
        short_code: ":heart:",
        emoji: "\u{2764}",
        aliases: &[],
    },
    Reaction {
        name: "HOORAY",
        short_code: ":hooray:",
        emoji: "\u{1f389}",
        aliases: &[":tada:"],
    },
    Reaction {
        name: "SHIP",
        short_code: ":ship:",
        emoji: "\u{1f6a2}",
        aliases: &[],
    },
];

/// The reaction value that REMOVES the caller's reaction rather than naming one:
/// "To remove a reaction, provide a value of blank or null. You can also provide
/// the value of none."
/// (`smithy_query(query="doc",shape="PutCommentReactionInput",member="reactionValue")`).
pub const REACTION_NONE: &str = "none";

/// A reaction value reduced to the one comparable form every lookup in the table
/// runs against: trimmed, lowercased, and with the Unicode variation selector an
/// emoji may carry (U+FE0F) removed, so `"❤️"` and `"❤"` are the one reaction the
/// table lists.
fn normalized_reaction_value(value: &str) -> String {
    value
        .trim()
        .chars()
        .filter(|character| *character != '\u{fe0f}')
        .flat_map(char::to_lowercase)
        .collect()
}

/// The reaction a reaction value names, or `None` when the reaction table holds
/// no such reaction.
///
/// A caller may send a reaction as any of the forms the table lists — its name,
/// a short code, the graphic or the Unicode codepoint — so the value is first
/// reduced to one comparable form ([`normalized_reaction_value`]).
pub fn canonical_reaction(value: &str) -> Option<&'static Reaction> {
    let normalized = normalized_reaction_value(value);
    REACTION_TABLE
        .iter()
        .find(|reaction| reaction.named_by(&normalized))
}

/// The form a reaction a request named is HELD as, which is the form the caller that
/// left it reads back in `callerReactions` — or `None` when the table holds no such
/// reaction.
///
/// A reaction NAMED by name is held under that name; every other form a reaction may
/// be given in — a short code, one of the further short codes that spell it, the
/// graphic, the Unicode codepoint — is held under the reaction's own short code. So
/// what a caller reads back is the published form of what it sent rather than the
/// bytes it sent, while `reactionCounts` tallies every form of one reaction together
/// under that reaction's name ([`Reaction::name`]).
pub fn held_reaction_value(value: &str) -> Option<&'static str> {
    let normalized = normalized_reaction_value(value);
    let reaction = REACTION_TABLE
        .iter()
        .find(|reaction| reaction.named_by(&normalized))?;
    Some(if reaction.name.eq_ignore_ascii_case(&normalized) {
        reaction.name
    } else {
        reaction.short_code
    })
}

/// Does this reaction value ask for the caller's reaction to be REMOVED rather
/// than naming one? Blank, or the documented value `none`.
pub fn is_reaction_removal(value: &str) -> bool {
    let trimmed = value.trim();
    trimmed.is_empty() || trimmed.eq_ignore_ascii_case(REACTION_NONE)
}
