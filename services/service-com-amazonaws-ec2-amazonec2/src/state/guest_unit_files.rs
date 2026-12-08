// SPDX-License-Identifier: CC0-1.0

//! The UNIT FILES one instance's guest holds, and what the unit each of them declares runs.
//!
//! # The rule this module implements
//!
//! An init system's units are the UNIT FILES the machine holds: "unit configuration files …
//! are loaded from … /etc/systemd/system, /run/systemd/system, /usr/lib/systemd/system"
//! ([`UNIT_DIRECTORIES`]), so a unit something WROTE into one of those directories is a unit
//! of that machine exactly as one a package shipped is. What such a unit runs is the command
//! line its own `[Service]` section declares (`ExecStart=`), in the directory it names
//! (`WorkingDirectory=`) — so a unit whose command starts a server leaves that server
//! listening, and a client that reads the machine afterwards reads what the unit started.
//!
//! This is the half of the init system a guest's own program supplies rather than the
//! distribution: a workload that is not one of the packaged servers
//! ([`::service_common::static_web_servers::WEB_SERVER_PACKAGES`]) is deployed by writing its
//! unit file and starting its unit, which is the documented way to run anything of one's own
//! on a machine of this family. A machine whose init system knew only the packaged units
//! would report every such deployment as a unit it has no file for, and nothing the workload
//! serves could be reached.
//!
//! # What is here and what is not
//!
//! This module READS text: which path a unit's file is at, and what that file declares. It
//! runs nothing and reaches no host path — the guest's own program environment is what
//! performs the declared command line, in that machine's own session
//! ([`super::guest_services`]) — and a file this reading finds nothing runnable in declares a
//! unit that starts nothing.
//!
//! The syntax is systemd's own, which is not an INI dialect any maintained parser reads: a
//! value may be CONTINUED on the next line with a trailing `\`, the same key may be assigned
//! several times, and an assignment with an EMPTY value RESETS what the lines before it
//! declared ("assigning an empty string to … resets the list"). The one piece of it a crate
//! does read is the WORD SPLITTING of a command line, which is the POSIX quoting
//! `shell-words` implements — the same reader this crate splits every other caller-supplied
//! command line with.

use ::service_common::posix_shell_session::ProgramFiles;
use ::service_common::static_web_servers::UNIT_SUFFIX;

/// The directories the init system loads unit files out of, in the order it PREFERS them:
/// the machine's own configuration first, then the runtime directory, then the ones a
/// package's units are installed into (`systemd.unit(5)`, "Unit Load Path").
pub const UNIT_DIRECTORIES: &[&str] = &[
    "/etc/systemd/system",
    "/run/systemd/system",
    "/usr/local/lib/systemd/system",
    "/usr/lib/systemd/system",
    "/lib/systemd/system",
];

/// How many lines of ONE unit file this reading reads.
///
/// THE EMULATOR'S OWN BOUND, not a documented one: a unit file is caller-supplied text, so
/// what reading one costs is bounded here rather than by the length the caller chose. Far
/// above any unit file a workload is deployed with.
pub const MAX_UNIT_FILE_LINES: usize = 512;

/// The section of a unit file that declares what the unit RUNS.
const SERVICE_SECTION: &str = "service";

/// The assignments of that section this reading reads: the command line the unit runs, the
/// directory it runs in, what KIND of service it is, and whether a service that has finished
/// counts as active.
const EXEC_START_KEY: &str = "execstart";
const WORKING_DIRECTORY_KEY: &str = "workingdirectory";
const TYPE_KEY: &str = "type";
const REMAIN_AFTER_EXIT_KEY: &str = "remainafterexit";

/// The `Type=` whose service has FINISHED by the time the start returns: "oneshot … the
/// service manager will consider the unit up after the main process exits"
/// (`systemd.service(5)`). Every other type leaves a process running, which is what makes
/// the unit active.
const ONESHOT_TYPE: &str = "oneshot";

/// The values systemd reads as true for a boolean assignment (`systemd.syntax(7)`).
const TRUE_VALUES: &[&str] = &["1", "yes", "true", "on"];

/// The characters a command line may begin with that change HOW the command is run rather
/// than naming it: "@", "-", ":", "+", "!" and "!!" (`systemd.service(5)`, "Command lines").
/// None of them is part of the program's name.
const COMMAND_PREFIXES: &[char] = &['@', '-', ':', '+', '!'];

/// ONE unit, as the unit file the machine holds declares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredUnit {
    /// The unit's name without the suffix its file carries, which is the name the init
    /// system's control program is invoked with and the name this guest records what the
    /// unit started under ([`super::guest_services::GuestRuntime`]).
    pub name: String,
    /// The path of the file that declares it, which is what a diagnostic about the unit
    /// names.
    pub path: String,
    /// The command line the unit runs, as the words `ExecStart=` declares — empty for a file
    /// that declares none, which is a unit that starts nothing.
    pub exec_start: Vec<String>,
    /// The directory that command runs in (`WorkingDirectory=`), or `None` for a unit that
    /// names none.
    pub working_directory: Option<String>,
    /// Whether the unit is still ACTIVE once its command has returned: a `oneshot` service
    /// is up while its one process runs and down again afterwards unless it declares
    /// `RemainAfterExit=yes` ("the service … is considered active even when all its
    /// processes exited"), and every other type runs a process that stays.
    pub remains_active: bool,
}

/// The unit `unit` names, where the machine holds a unit file for it — `None` for a unit no
/// file of [`UNIT_DIRECTORIES`] declares, which is a unit the init system has no file for.
///
/// `unit` is the operand the control program was invoked with, which may carry the suffix or
/// leave it off: `systemctl start health` and `systemctl start health.service` name one unit,
/// because the service is the default unit type a name without a suffix is read as.
#[must_use]
pub fn declared_unit(unit: &str, files: &dyn ProgramFiles) -> Option<DeclaredUnit> {
    let name = unit.trim().trim_end_matches(UNIT_SUFFIX);
    if name.is_empty() || name.contains('/') {
        return None;
    }
    let file_name = format!("{name}{UNIT_SUFFIX}");
    for directory in UNIT_DIRECTORIES {
        let path = format!("{directory}/{file_name}");
        if let Some(contents) = files.read(&path) {
            return Some(declared_in(name, &path, &contents));
        }
    }
    None
}

/// The unit the file at `path` declares, read out of its `contents`.
fn declared_in(name: &str, path: &str, contents: &str) -> DeclaredUnit {
    let mut unit = DeclaredUnit {
        name: name.to_string(),
        path: path.to_string(),
        exec_start: Vec::new(),
        working_directory: None,
        remains_active: true,
    };
    let mut kind: Option<String> = None;
    let mut remain_after_exit = false;
    for assignment in assignments(contents) {
        if assignment.section != SERVICE_SECTION {
            continue;
        }
        match assignment.key.as_str() {
            EXEC_START_KEY => {
                // "assigning an empty string … resets the list": a reset leaves the unit with
                // no command at all, and any other assignment is the command it runs.
                unit.exec_start = command_words(&assignment.value);
            }
            WORKING_DIRECTORY_KEY => {
                unit.working_directory =
                    (!assignment.value.is_empty()).then(|| assignment.value.clone());
            }
            TYPE_KEY => kind = Some(assignment.value.to_ascii_lowercase()),
            REMAIN_AFTER_EXIT_KEY => remain_after_exit = is_true(&assignment.value),
            _ => {}
        }
    }
    unit.remains_active = kind.as_deref() != Some(ONESHOT_TYPE) || remain_after_exit;
    unit
}

/// ONE assignment a unit file carries: the section it stands in, its key and its value.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Assignment {
    /// The section's name, lowercased — empty for an assignment standing before any section.
    section: String,
    /// The key, lowercased: "the key names are case sensitive" is not the rule systemd reads
    /// them by, and a unit file written with either spelling declares the same thing.
    key: String,
    /// The value as written, trimmed of the space around it.
    value: String,
}

/// The assignments `contents` carries, in the file's own order, each with the SECTION it
/// stands in.
///
/// A comment line (`#`, `;`), a blank line and a line that is no assignment at all carry
/// none. A value CONTINUED with a trailing `\` is joined with the line after it, as the
/// syntax states, and no more than [`MAX_UNIT_FILE_LINES`] lines are read.
fn assignments(contents: &str) -> Vec<Assignment> {
    let mut read: Vec<Assignment> = Vec::new();
    let mut section = String::new();
    let mut continued: Option<String> = None;
    for line in contents.lines().take(MAX_UNIT_FILE_LINES) {
        let line = line.trim();
        if let Some(held) = continued.take() {
            let joined = match line.strip_suffix('\\') {
                Some(more) => {
                    continued = Some(format!("{held} {}", more.trim_end()));
                    continue;
                }
                None => format!("{held} {line}"),
            };
            push_assignment(&joined, &section, &mut read);
            continue;
        }
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(named) = line.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            section = named.trim().to_ascii_lowercase();
            continue;
        }
        if let Some(more) = line.strip_suffix('\\') {
            continued = Some(more.trim_end().to_string());
            continue;
        }
        push_assignment(line, &section, &mut read);
    }
    if let Some(held) = continued {
        push_assignment(&held, &section, &mut read);
    }
    read
}

/// Read `line` as one assignment of `section` and keep it, or leave `read` alone for a line
/// that is none.
fn push_assignment(line: &str, section: &str, read: &mut Vec<Assignment>) {
    let Some((key, value)) = line.split_once('=') else {
        return;
    };
    read.push(Assignment {
        section: section.to_string(),
        key: key.trim().to_ascii_lowercase(),
        value: value.trim().to_string(),
    });
}

/// The words one command-line assignment declares: the POSIX quoting `shell-words` reads,
/// with the prefix characters that change how the command is run taken off its program name.
///
/// A value this reader cannot split — one with an unbalanced quote — declares no command at
/// all, exactly as a value that is empty does.
fn command_words(value: &str) -> Vec<String> {
    let Ok(words) = ::shell_words::split(value) else {
        return Vec::new();
    };
    let mut words = words.into_iter();
    let Some(program) = words.next() else {
        return Vec::new();
    };
    let program = program.trim_start_matches(|character| COMMAND_PREFIXES.contains(&character));
    if program.is_empty() {
        return Vec::new();
    }
    let mut line = vec![program.to_string()];
    line.extend(words);
    line
}

/// Whether a boolean assignment's `value` is one of the spellings of true.
fn is_true(value: &str) -> bool {
    TRUE_VALUES
        .iter()
        .any(|spelling| value.eq_ignore_ascii_case(spelling))
}

#[cfg(test)]
mod tests {
    use ::std::collections::BTreeMap;

    use super::*;

    /// A tree holding the files it was seeded with, as a program of the guest reaches one.
    #[derive(Debug, Default)]
    struct Tree(BTreeMap<String, String>);

    impl ProgramFiles for Tree {
        fn read(&self, path: &str) -> Option<String> {
            self.0.get(path).cloned()
        }

        fn write(&mut self, path: &str, contents: &str) -> bool {
            self.0.insert(path.to_string(), contents.to_string());
            true
        }

        fn remove(&mut self, path: &str) -> bool {
            self.0.remove(path).is_some()
        }

        fn entries_in(&self, _path: &str) -> Vec<String> {
            Vec::new()
        }
    }

    /// RULE: the unit a verb names is the unit file the machine holds for it, whichever of
    /// the load directories holds it and whether or not the operand spelled the suffix.
    #[test]
    fn a_unit_is_read_out_of_the_file_the_machine_holds() {
        for directory in UNIT_DIRECTORIES {
            let mut tree = Tree::default();
            tree.write(
                &format!("{directory}/health.service"),
                "[Service]\nExecStart=/usr/bin/python3 -m http.server 8080\n",
            );
            for operand in ["health", "health.service", " health "] {
                let declared = declared_unit(operand, &tree).unwrap_or_else(|| {
                    panic!("case {operand:?} in {directory}: the unit file declares a unit")
                });
                assert_eq!(
                    declared.name, "health",
                    "case {operand:?} in {directory}: expected the unit's own name, got \
                     {declared:?}"
                );
                assert_eq!(
                    declared.exec_start,
                    vec![
                        "/usr/bin/python3".to_string(),
                        "-m".to_string(),
                        "http.server".to_string(),
                        "8080".to_string()
                    ],
                    "case {operand:?} in {directory}: expected the declared command line, got \
                     {declared:?}"
                );
            }
        }
    }

    /// RULE: a unit no file of the load path declares is a unit the init system has none of.
    #[test]
    fn a_unit_nothing_declares_is_no_unit_of_the_machine() {
        let mut tree = Tree::default();
        tree.write("/tmp/health.service", "[Service]\nExecStart=/bin/true\n");
        for operand in ["health", "", "/etc/systemd/system/health.service", "..", "x/y"] {
            assert_eq!(
                declared_unit(operand, &tree),
                None,
                "case {operand:?}: expected no unit, got {:?}",
                declared_unit(operand, &tree)
            );
        }
    }

    /// One row of the declaration table: the case, the file's text, the command line it
    /// declares, the directory that command runs in, and whether the unit remains active once
    /// it returns.
    type DeclarationRow = (
        &'static str,
        &'static str,
        Vec<&'static str>,
        Option<&'static str>,
        bool,
    );

    /// RULE: what the file declares is what the unit runs — the continued line, the repeated
    /// assignment, the reset, the quoted word, the prefix character, the working directory
    /// and the two kinds of service.
    #[test]
    fn the_declaration_is_read_as_the_syntax_states() {
        let rows: Vec<DeclarationRow> = vec![
            (
                "a value continued on the next line",
                "[Service]\nExecStart=/usr/bin/python3 -m http.server \\\n  8080 --directory /srv\n",
                vec!["/usr/bin/python3", "-m", "http.server", "8080", "--directory", "/srv"],
                None,
                true,
            ),
            (
                "the later assignment of the same key",
                "[Service]\nExecStart=/bin/first\nExecStart=/bin/second\n",
                vec!["/bin/second"],
                None,
                true,
            ),
            (
                "an assignment that resets the command",
                "[Service]\nExecStart=/bin/first\nExecStart=\n",
                vec![],
                None,
                true,
            ),
            (
                "a quoted argument and a prefix character",
                "[Service]\nExecStart=-/usr/sbin/nginx -g \"daemon off;\"\n",
                vec!["/usr/sbin/nginx", "-g", "daemon off;"],
                None,
                true,
            ),
            (
                "the directory the command runs in",
                "[Unit]\nDescription=x\n[Service]\nWorkingDirectory=/srv/pages\nExecStart=/usr/bin/python3 -m http.server 8080\n",
                vec!["/usr/bin/python3", "-m", "http.server", "8080"],
                Some("/srv/pages"),
                true,
            ),
            (
                "a service that has finished when its command returns",
                "[Service]\nType=oneshot\nExecStart=/bin/echo done\n",
                vec!["/bin/echo", "done"],
                None,
                false,
            ),
            (
                "the same service asked to count as active afterwards",
                "[Service]\nType=oneshot\nRemainAfterExit=yes\nExecStart=/bin/echo done\n",
                vec!["/bin/echo", "done"],
                None,
                true,
            ),
            (
                "an assignment outside the section that declares what runs",
                "[Install]\nExecStart=/bin/nothing\n",
                vec![],
                None,
                true,
            ),
            (
                "the same key in a LATER section, which declares nothing about what runs",
                "[Service]\nExecStart=/bin/ok\n[Install]\nWantedBy=multi-user.target\nExecStart=/bin/nothing\n",
                vec!["/bin/ok"],
                None,
                true,
            ),
            (
                "a commented-out command",
                "[Service]\n# ExecStart=/bin/nothing\n; ExecStart=/bin/neither\n",
                vec![],
                None,
                true,
            ),
        ];
        for (case, contents, words, working, remains) in rows {
            let declared = declared_in("health", "/etc/systemd/system/health.service", contents);
            assert_eq!(
                declared.exec_start,
                words
                    .iter()
                    .map(|word| (*word).to_string())
                    .collect::<Vec<String>>(),
                "case {case:?}: expected the declared command line, got {declared:?}"
            );
            assert_eq!(
                declared.working_directory.as_deref(),
                working,
                "case {case:?}: expected the declared directory, got {declared:?}"
            );
            assert_eq!(
                declared.remains_active, remains,
                "case {case:?}: expected the unit to remain active {remains}, got {declared:?}"
            );
        }
    }
}
