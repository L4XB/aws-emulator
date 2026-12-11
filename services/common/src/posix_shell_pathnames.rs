// SPDX-License-Identifier: CC0-1.0

//! The PATHNAMES a bounded shell program names: the two utilities that write one component of a
//! path, and the pathnames a word carrying a shell PATTERN expands to.
//!
//! # The rule this module implements
//!
//! A program written for a tree names the paths of that tree two ways, and both are the shell's
//! own:
//!
//! * by asking which part of a path it is holding — "basename — return non-directory portion of
//!   a pathname" and "dirname — return directory portion of pathname", the pair a program writes
//!   when it puts a file it found in one directory under another
//!   (`cp "$f" "$out/$(basename "$f")"`);
//! * by naming the files themselves with a PATTERN — "the pathname expansion … the word shall be
//!   regarded as a pattern" — where "the word shall be replaced with … the pathnames that match
//!   the pattern", sorted, and "if the pattern does not match any existing filenames … the word
//!   shall be left unchanged" (POSIX, Pathname Expansion). That is what makes `for f in DIR/*`
//!   iterate over the files of a directory rather than over the one word that was written.
//!
//! Both answers come out of the words the program wrote and out of the tree the session holds:
//! nothing here opens a host path, resolves a host `PATH` or starts a process.
//!
//! # What is here, and what is the session's
//!
//! The two utilities are PURE text, so their whole reading is here
//! ([`base_name`], [`directory_name`], dispatched by [`written`]). Pathname expansion needs the
//! TREE, which only the session holds, so the pieces that do not — whether a word is one the
//! expansion is performed on at all ([`expands_to_pathnames`]), how a pattern is split into the
//! components it matches directory by directory ([`pattern_components`]), and which names a
//! component matches ([`component_matches`]) — are here, and the walk over the tree is the
//! session's own (`crate::posix_shell_session`'s `tree_pathname_matches`).

/// The utility that writes the NAME part of a path: "basename — return non-directory portion of
/// a pathname".
pub const BASE_NAME_COMMAND: &str = "basename";

/// The utility that writes the DIRECTORY part of a path: "dirname — return directory portion of
/// pathname".
pub const DIRECTORY_NAME_COMMAND: &str = "dirname";

/// The two utilities above, as the names a command line invokes them by.
///
/// Each one's whole effect is the line it writes about the path it was given, which is what makes
/// it a command a session can perform in process.
pub const PATHNAME_COMMANDS: &[&str] = &[BASE_NAME_COMMAND, DIRECTORY_NAME_COMMAND];

/// What the utility `name` writes for `arguments`, and `None` when `name` is neither of the two
/// or the invocation named no path at all — which is that utility's own usage failure ("the
/// string operand" is required of both).
///
/// The operands are the words that are no option, so an invocation carrying one of the options
/// either utility takes still names its path; `basename` takes a SUFFIX as its second operand,
/// which it removes from the name it writes.
#[must_use]
pub fn written(name: &str, arguments: &[String]) -> Option<String> {
    let operands: Vec<&str> = arguments
        .iter()
        .map(String::as_str)
        .filter(|word| !word.starts_with('-'))
        .collect();
    let path = *operands.first()?;
    match name {
        BASE_NAME_COMMAND => Some(base_name(path, operands.get(1).copied())),
        DIRECTORY_NAME_COMMAND => Some(directory_name(path)),
        _ => None,
    }
}

/// The NAME part of `path`, as `basename` writes it: the final component with its trailing
/// separators removed, less `suffix` where the operand named one and the name is not that suffix
/// itself ("if the suffix operand is present and is identical to the remaining portion of
/// string, the suffix shall not be removed").
#[must_use]
pub fn base_name(path: &str, suffix: Option<&str>) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        // Separators alone name the root; nothing at all is nothing to name.
        return match path.is_empty() {
            true => String::new(),
            false => "/".to_string(),
        };
    }
    let name = trimmed.rsplit('/').next().unwrap_or(trimmed);
    match suffix {
        Some(suffix) if !suffix.is_empty() && name != suffix => {
            name.strip_suffix(suffix).unwrap_or(name).to_string()
        }
        _ => name.to_string(),
    }
}

/// The DIRECTORY part of `path`, as `dirname` writes it: the path "with the final component and
/// its trailing separators removed", a path holding no separator at all answered with the
/// working directory (`.`), and a path of separators alone with the root.
#[must_use]
pub fn directory_name(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return match path.is_empty() {
            true => ".".to_string(),
            false => "/".to_string(),
        };
    }
    let Some(cut) = trimmed.rfind('/') else {
        return ".".to_string();
    };
    let directory = trimmed[..cut].trim_end_matches('/');
    match directory.is_empty() {
        true => "/".to_string(),
        false => directory.to_string(),
    }
}

/// The characters that make a word a PATTERN the pathnames of a tree are matched against: "the
/// characters `?`, `*` and `[`" (POSIX, Pathname Expansion).
///
/// The bracket expression is listed because a word carrying one IS a pattern; which names it
/// matches is decided by the one shell pattern match this workspace has
/// ([`component_matches`]).
const PATTERN_CHARACTERS: [char; 3] = ['*', '?', '['];

/// The two of [`PATTERN_CHARACTERS`] that make a word one pathname expansion is performed on at
/// all ([`expands_to_pathnames`]).
///
/// A bracket expression alone does not: a word spelling a character class as its own operand
/// (`tr [:lower:] [:upper:]`) is the text that utility was given, and reading it as a pattern
/// over the tree would replace an operand the program wrote with a filename it never named.
const EXPANDING_CHARACTERS: [char; 2] = ['*', '?'];

/// Whether the result of expanding `text` is matched against the PATHNAMES of the tree the
/// session works over.
///
/// "The pathname expansion … the word shall be regarded as a pattern", and a QUOTED character of
/// a word is not part of one: `"*"` is the literal word. The test is therefore made on the word
/// AS WRITTEN, before anything of it is expanded, and it is deliberately conservative — the same
/// reading field splitting takes of a word (`crate::posix_shell_session`'s `splits_into_fields`):
/// a word carrying a quote at all is left as the word it is rather than matched on a guess about
/// which of its bytes were quoted.
#[must_use]
pub fn expands_to_pathnames(text: &str) -> bool {
    text.contains(EXPANDING_CHARACTERS) && !text.contains(['"', '\''])
}

/// Whether `word` carries a pattern character at all, which is what makes ONE component of a
/// path a pattern to match the names of a directory against rather than a name to descend into.
#[must_use]
pub fn is_pattern(word: &str) -> bool {
    word.contains(PATTERN_CHARACTERS)
}

/// The components `pattern` matches directory by directory, and whether it is an ABSOLUTE
/// pattern — one whose first component is matched against the root of the tree.
///
/// A run of separators is the one separator it is, and a `.` component names the directory it
/// stands in, so neither contributes a component to match: the components are the names the walk
/// compares, and the walk joins them back with the one separator between them.
#[must_use]
pub fn pattern_components(pattern: &str) -> (bool, Vec<&str>) {
    (
        pattern.starts_with('/'),
        pattern
            .split('/')
            .filter(|part| !part.is_empty() && *part != ".")
            .collect(),
    )
}

/// Whether the pattern component `pattern` matches the entry name `name`, and `None` for a
/// pattern the comparison does not READ — which leaves the word carrying it unexpanded rather
/// than matched as text it does not spell.
///
/// The comparison is this workspace's one shell pattern match
/// (`crate::posix_shell_session::case_pattern_matches`, which reads `*` and `?`), and the one
/// rule pathname expansion adds to it is about the names a pattern does not reach: "the
/// implementation shall … not match a filename whose first character is a period unless the
/// pattern's first character is a period as well".
#[must_use]
pub fn component_matches(pattern: &str, name: &str) -> Option<bool> {
    if name.starts_with('.') && !pattern.starts_with('.') {
        return Some(false);
    }
    crate::posix_shell_session::case_pattern_matches(pattern, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: each utility writes the component of the path POSIX defines it to write. The rows
    /// differ along the FORM of the path — a plain file, a file in a directory, a path with
    /// trailing separators, a bare name, the root, and nothing at all — and along the suffix
    /// operand `basename` takes.
    #[test]
    fn each_utility_writes_the_component_posix_defines() {
        // (case, the invocation's operands, what `basename` writes, what `dirname` writes)
        let rows: [(&str, &[&str], &str, &str); 8] = [
            ("a file in a directory", &["/opt/ml/input/a.txt"], "a.txt", "/opt/ml/input"),
            ("a bare name", &["a.txt"], "a.txt", "."),
            ("a path with a trailing separator", &["/opt/ml/input/"], "input", "/opt/ml"),
            ("a name directly under the root", &["/held"], "held", "/"),
            ("the root itself", &["/"], "/", "/"),
            ("nothing at all", &[""], "", "."),
            // "basename string [suffix]": the suffix is removed from the name it writes.
            ("a suffix the name ends in", &["/tmp/report.csv", ".csv"], "report", "/tmp"),
            // "If the suffix operand is present and is identical to the remaining portion of
            // string, the suffix shall not be removed."
            ("a suffix identical to the name", &[".csv", ".csv"], ".csv", "."),
        ];
        for (case, operands, name, directory) in rows {
            let words: Vec<String> = operands.iter().map(|word| (*word).to_string()).collect();
            let wrote = written(BASE_NAME_COMMAND, &words);
            assert_eq!(
                wrote.as_deref(),
                Some(name),
                "case {case:?}: expected basename of {operands:?} to be {name:?}, got {wrote:?}"
            );
            let wrote = written(DIRECTORY_NAME_COMMAND, &words);
            assert_eq!(
                wrote.as_deref(),
                Some(directory),
                "case {case:?}: expected dirname of {operands:?} to be {directory:?}, got \
                 {wrote:?}"
            );
        }
    }

    /// RULE: an invocation that names no path at all is the utility's own usage failure, and a
    /// name neither utility answers to is answered by nothing.
    #[test]
    fn an_invocation_naming_no_path_is_answered_by_nothing() {
        // (case, the command name, the operands)
        let rows: [(&str, &str, &[&str]); 3] = [
            ("basename with no operand", BASE_NAME_COMMAND, &[]),
            ("dirname with an option alone", DIRECTORY_NAME_COMMAND, &["-z"]),
            ("a name neither utility answers to", "cat", &["/tmp/held"]),
        ];
        for (case, name, operands) in rows {
            let words: Vec<String> = operands.iter().map(|word| (*word).to_string()).collect();
            let wrote = written(name, &words);
            assert!(
                wrote.is_none(),
                "case {case:?}: expected no line to be written, got {wrote:?}"
            );
        }
    }

    /// RULE: a word is matched against the pathnames of the tree when it carries a pattern
    /// character none of its text quoted. The rows differ along which character it carries and
    /// whether the word is quoted.
    #[test]
    fn only_an_unquoted_pattern_word_is_matched_against_pathnames() {
        // (case, the word as the program wrote it, whether it is matched)
        let rows: [(&str, &str, bool); 7] = [
            ("a trailing wildcard", "/opt/ml/input/*", true),
            ("one character", "report-?.csv", true),
            ("no pattern character at all", "/opt/ml/input/a.txt", false),
            ("a quoted wildcard", "\"*\"", false),
            ("a wildcard beside a quoted piece", "\"$DIR\"/*", false),
            // A character class a utility was given as its operand is that utility's text.
            ("a bracket expression alone", "[:lower:]", false),
            ("a singly quoted wildcard", "'*'", false),
        ];
        for (case, word, matched) in rows {
            assert_eq!(
                expands_to_pathnames(word),
                matched,
                "case {case:?}: expected {word:?} to be matched={matched}"
            );
        }
    }

    /// RULE: a component matches the entry names its pattern spells, and reaches no name
    /// beginning with a period unless the pattern begins with one too.
    #[test]
    fn a_component_matches_the_names_its_pattern_spells() {
        // (case, the component, the entry name, whether it matches)
        let rows: [(&str, &str, &str, Option<bool>); 6] = [
            ("a trailing wildcard", "*", "a.txt", Some(true)),
            ("a suffix the name has", "*.txt", "a.txt", Some(true)),
            ("a suffix the name has not", "*.csv", "a.txt", Some(false)),
            ("one character", "?.txt", "a.txt", Some(true)),
            ("a hidden name a plain pattern does not reach", "*", ".held", Some(false)),
            ("the same name under a pattern that begins with a period", ".*", ".held", Some(true)),
        ];
        for (case, pattern, name, expected) in rows {
            let matched = component_matches(pattern, name);
            assert_eq!(
                matched, expected,
                "case {case:?}: expected {pattern:?} against {name:?} to be {expected:?}, got \
                 {matched:?}"
            );
        }
    }

    /// RULE: the components a pattern is walked by are the names between its separators, with a
    /// run of separators read as one and a `.` component naming the directory it stands in.
    #[test]
    fn the_components_of_a_pattern_are_the_names_between_its_separators() {
        // (case, the pattern, whether it is absolute, its components)
        let rows: [(&str, &str, bool, &[&str]); 4] = [
            ("an absolute pattern", "/opt/ml/input/*", true, &["opt", "ml", "input", "*"]),
            ("a relative one", "input/*.txt", false, &["input", "*.txt"]),
            ("a run of separators", "/opt//ml/*", true, &["opt", "ml", "*"]),
            ("a component naming the directory it stands in", "./*", false, &["*"]),
        ];
        for (case, pattern, absolute, components) in rows {
            let (is_absolute, walked) = pattern_components(pattern);
            assert_eq!(
                is_absolute, absolute,
                "case {case:?}: expected absolute={absolute}, got {is_absolute}"
            );
            assert_eq!(
                walked, components,
                "case {case:?}: expected the components {components:?}, got {walked:?}"
            );
        }
    }
}
