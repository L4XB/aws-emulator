// SPDX-License-Identifier: CC0-1.0

//! The ONE TREE a shell session works over, as the session itself reaches it: resolving a path
//! a program named against the directory the session is in, reading and writing a file of that
//! tree, and the questions about what it holds — its files, its directories and what is mounted
//! into it.
//!
//! Split out of the session's own module so that each file groups one concern: this is every
//! method of [`ShellSession`] whose subject is the TREE, and nothing else. No behaviour is
//! stated here that was not stated there: the paths, the bounds and the failures are the
//! session's own.

use super::*;

impl ShellSession {
    /// `path` as the tree this session works over keys it: a path a program named WITHOUT a
    /// directory is resolved against this session's working directory, which is what `cd`
    /// changes ([`Self::run_change_directory`]), and `./name` and `name` are the same file.
    ///
    /// A session whose tree is its OWN keys a file by the path the program named, so the path
    /// is left exactly as written — unless the caller gave that tree a ROOT
    /// ([`Self::rooted_at`]), which is a directory the program is IN: the path is then resolved
    /// against the working directory the way a machine's is, and the KEY is what that resolves
    /// to taken relative to the root, so the tree still keys a file by the path the program's
    /// own commands name it by. A path that resolves OUTSIDE the root keeps the absolute form
    /// it resolved to, because it is no file of that tree.
    pub(super) fn at(&self, path: &str) -> String {
        if let (None, Some(root)) = (self.volume.as_ref(), self.tree_root.as_ref()) {
            let resolved = self.absolute_path(path);
            let under = format!("{}/", root.trim_end_matches('/'));
            return match resolved.strip_prefix(&under) {
                Some(relative) => relative.to_string(),
                // The root ITSELF is the tree's own root, which is the empty path.
                None if resolved == root.trim_end_matches('/') => String::new(),
                None => resolved,
            };
        }
        if self.volume.is_none() {
            return path.to_string();
        }
        let named = path.trim();
        let folded = named.strip_prefix("./").unwrap_or(named);
        if folded.starts_with('/') {
            return folded.to_string();
        }
        if folded.is_empty() || folded == "." {
            return self.working_directory.clone();
        }
        format!(
            "{}/{folded}",
            self.working_directory
                .trim_end_matches('/')
        )
    }

    /// Whether `path` names something no filesystem these sessions stand for resolves — a
    /// component past `NAME_MAX`, or a whole path past `PATH_MAX`, both counted in BYTES
    /// ([`crate::posix_shell_volume::path_within_the_limits`]) — as the refusal every
    /// operation on such a path reports, and `None` for a path inside both.
    ///
    /// Asked BEFORE the tree is touched, by every file operation of the shared utilities: a
    /// path a filesystem cannot resolve is not a path that is missing, so it is reported as the
    /// `ENAMETOOLONG` it is rather than as a path there is nothing at.
    pub(super) fn name_refusal(&self, path: &str) -> Option<FileRefusal> {
        (!crate::posix_shell_volume::path_within_the_limits(&self.at(path)))
            .then_some(FileRefusal::NameTooLong)
    }

    /// The ABSOLUTE path `path` names, as a machine resolves one: a path a program named
    /// without a directory is taken against the directory the session is in, and `.` and `..`
    /// are resolved away (`crate::posix_shell_volume::resolved_path`).
    ///
    /// Where the tree's own KEY for that path is what the caller needs, [`Self::at`] is the
    /// question — a rooted own tree keys a file relative to its root — and this is the path
    /// that key stands for, which is what a question about WHERE in the environment the file
    /// sits is answered against ([`Self::outside_the_writable_directories`]).
    pub(super) fn absolute_path(&self, path: &str) -> String {
        let named = path.trim();
        let absolute = if named.starts_with('/') {
            named.to_string()
        } else {
            format!("{}/{named}", self.working_directory.trim_end_matches('/'))
        };
        crate::posix_shell_volume::resolved_path(&absolute).unwrap_or(absolute)
    }

    /// Whether `path` lies outside every directory this session's own tree may be WRITTEN in
    /// ([`ShellSession::writable_only_under`]) — the paths of an environment whose storage is
    /// read-only apart from those directories.
    ///
    /// `false` for a session that declared none, whose tree its programs may write
    /// throughout, and for one given a MACHINE's tree, which answers that question of its own
    /// mounts. A directory covers itself and everything under it.
    ///
    /// The NULL DEVICE is never one of them: it discards what is written to it rather than
    /// storing it anywhere, so no read-only file system makes it unwritable, and a program
    /// that sends a stream there is doing the one thing every such environment still performs.
    pub(super) fn outside_the_writable_directories(&self, path: &str) -> bool {
        if self.writable_only_under.is_empty() || self.volume.is_some() {
            return false;
        }
        let absolute = self.absolute_path(path);
        if absolute == NULL_DEVICE {
            return false;
        }
        !self.writable_only_under.iter().any(|directory| {
            let directory = directory.trim_end_matches('/');
            absolute == directory || absolute.starts_with(&format!("{directory}/"))
        })
    }

    /// What reading `path` answers in the tree this session reads: a machine's tree where it
    /// was given one, and its own otherwise.
    pub(super) fn read_path(&self, path: &str) -> Option<String> {
        match &self.volume {
            Some(volume) => volume.read(&self.at(path)),
            None => self.files.get(&file_path(&self.at(path))?).cloned(),
        }
    }

    /// [`Self::read_path`] as the BYTES that file holds, for a program of the environment whose
    /// files are not text ([`ProgramFiles::read_bytes`]).
    ///
    /// A machine's tree holds bytes, so its answer is the file itself; a session whose tree is
    /// its own holds text, so its answer is that text's bytes.
    pub(super) fn read_path_bytes(&self, path: &str) -> Option<Vec<u8>> {
        match &self.volume {
            Some(volume) => volume.read_bytes(&self.at(path)),
            None => Some(self.files.get(&file_path(&self.at(path))?)?.clone().into_bytes()),
        }
    }

    /// [`Self::read_path_bytes`] for a reader that states how many bytes of the file it will
    /// take: `wanted` is that count, and `None` is a reader that states none.
    ///
    /// It differs for a character DEVICE only, which has no end of its own and answers as many
    /// bytes as the read asks it for
    /// ([`crate::posix_shell_volume::ShellVolume::read_bytes_up_to`]) — so a utility taking a
    /// stated number of bytes off one (`head -c <n> /dev/zero`) is answered that many instead
    /// of the block a reader naming no count gets. The count is the program's own text, so it
    /// is weighed before anything is materialised: a device read is one of the places a line
    /// can make this process hold bytes, so it spends the allowance this run holds for its
    /// caller ([`ShellSession::holding_at_most`]) like the captures and the kept streams do —
    /// and a run that states no such allowance is held to the figure the TREE's own owner
    /// stated for one such read
    /// ([`crate::posix_shell_volume::ShellVolume::device_read_ceiling`]), so "no allowance" is
    /// never "no ceiling": the count a program wrote never reaches the device unweighed. A
    /// count past whichever ceiling applies is answered with the bytes up to it.
    pub(super) fn read_path_bytes_up_to(
        &self,
        path: &str,
        wanted: Option<usize>,
    ) -> Option<Vec<u8>> {
        match (&self.volume, wanted) {
            (Some(volume), Some(wanted)) => {
                // The count is weighed HERE, before the device is asked for anything: against
                // the run's own allowance where it stated one, and against the figure this
                // tree's owner stated for one such read either way — the owner of the tree is
                // what knows how large a block a read of it may cost.
                let most = volume.device_read_ceiling();
                let room = self.stream_room().unwrap_or(most).min(most);
                volume.read_bytes_up_to(&self.at(path), wanted.min(room))
            }
            _ => self.read_path_bytes(path),
        }
    }

    /// What the command being performed reads from STANDARD INPUT, and `None` when there is
    /// none to read.
    ///
    /// The file an input redirection names, when the command carries one (a session given a
    /// MACHINE's tree is the one that performs that form), and otherwise what the stage before
    /// it in a pipeline wrote. It is TAKEN: a stream is consumed by whoever reads it, so the
    /// command after it in the same pipeline reads nothing rather than the same bytes twice.
    /// There is no terminal behind this: a command with neither reads nothing at all.
    pub(super) fn standard_input(&mut self, redirections: &Redirections) -> Option<String> {
        // ONE reading of what standard input carries ([`Self::standard_input_bytes`]), as the
        // TEXT those bytes spell: a session's streams carry text, so this is what a command
        // reading them is handed.
        self.standard_input_bytes(redirections)
            .map(|held| String::from_utf8_lossy(&held).into_owned())
    }

    /// [`Self::standard_input`] as the BYTES it carries, for a utility whose answer follows from
    /// those bytes ([`super::posix_shell_text_filters::Filter::perform_over`]).
    ///
    /// The FILE an input redirection names is read as the bytes it holds — `sha256sum < FILE`
    /// reads the same file `sha256sum FILE` does — while a here-document and the stage before
    /// this command in a pipeline carry this session's own text, so their bytes are that text's.
    pub(super) fn standard_input_bytes(
        &mut self,
        redirections: &Redirections,
    ) -> Option<Vec<u8>> {
        // The text a here-document or here-string carries IS the input, and it is the
        // command's own: nothing of the tree is read for it.
        if let Some(text) = redirections.input_text.clone() {
            return Some(text.into_bytes());
        }
        if let Some(path) = redirections.input.clone() {
            return self.read_path_bytes(&path);
        }
        self.piped_input.take()
    }

    /// [`Self::standard_input`] for the utilities that READ it, with the status to answer when
    /// there is nothing to read ([`Self::read_standard_input_bytes`], where those two cases are
    /// worded), as the text those bytes spell.
    pub(super) fn read_standard_input(
        &mut self,
        name: &str,
        redirections: &Redirections,
    ) -> Result<String, i32> {
        // ONE reading, and one wording of the two cases there is nothing to read in
        // ([`Self::read_standard_input_bytes`]), as the text those bytes spell.
        self.read_standard_input_bytes(name, redirections)
            .map(|held| String::from_utf8_lossy(&held).into_owned())
    }

    /// [`Self::read_standard_input`] as the BYTES it carries ([`Self::standard_input_bytes`]):
    /// the one place the two nothing-to-read cases are worded — the utility's own failure for a
    /// file standard input was redirected from that the tree holds nothing at, reported on
    /// standard error in the utility's own wording as a named file is, and a command that could
    /// not run when there was no input at all.
    pub(super) fn read_standard_input_bytes(
        &mut self,
        name: &str,
        redirections: &Redirections,
    ) -> Result<Vec<u8>, i32> {
        let redirected = redirections.input.clone();
        match self.standard_input_bytes(redirections) {
            Some(input) => Ok(input),
            None => match redirected {
                Some(path) => {
                    let _ = self.write_stderr(
                        &format!("{name}: {path}: No such file or directory\n"),
                        redirections,
                    );
                    Err(self.config.statuses.failure)
                }
                None => Err(self.config.statuses.could_not_run),
            },
        }
    }

    /// Write `text` at `path` in the tree this session writes, replacing what is there or
    /// ADDING to it.
    ///
    /// `false` is a write that did not happen — a path the tree does not accept, an entry it
    /// will not let a program write, or a write past one of its bounds — which the command
    /// performing it reports.
    pub(super) fn write_path(&mut self, path: &str, text: &str, append: bool) -> bool {
        let resolved = self.at(path);
        if let Some(volume) = self.volume.as_mut() {
            return volume.write(&resolved, text, append);
        }
        // A path of an environment whose storage is READ-ONLY there is one no program of it
        // writes ([`Self::outside_the_writable_directories`]), whatever else the tree would
        // have taken.
        if self.outside_the_writable_directories(path) {
            return false;
        }
        let Some(path) = file_path(&resolved) else {
            return false;
        };
        let mut whole = if append {
            self.files.get(&path).cloned().unwrap_or_default()
        } else {
            String::new()
        };
        whole.push_str(text);
        if whole.len() > self.config.bounds.file_bytes {
            return false;
        }
        let displaced = self
            .files
            .get(&path)
            .map(|held| path.len().saturating_add(held.len()));
        if displaced.is_none() && self.files.len() >= self.config.bounds.files {
            return false;
        }
        let would_hold = self
            .tree_bytes
            .saturating_sub(displaced.unwrap_or(0))
            .saturating_add(path.len())
            .saturating_add(whole.len());
        if would_hold > self.config.bounds.tree_bytes {
            return false;
        }
        self.tree_bytes = would_hold;
        self.files.insert(path, whole);
        true
    }

    /// [`Self::write_path`] of BYTES, for a program of the environment whose files are not text
    /// ([`ProgramFiles::write_bytes`]).
    ///
    /// A machine's tree holds bytes, so the bytes are written as they are; a session whose tree
    /// is its own holds text, so bytes that are no text at all are a write it cannot take.
    pub(super) fn write_path_bytes(&mut self, path: &str, bytes: &[u8], append: bool) -> bool {
        let resolved = self.at(path);
        if let Some(volume) = self.volume.as_mut() {
            return volume.write_bytes(&resolved, bytes, append);
        }
        match ::std::str::from_utf8(bytes) {
            Ok(text) => self.write_path(path, text, append),
            Err(_) => false,
        }
    }

    /// Whether `path` is one the tree this session works over will let a program READ but not
    /// WRITE: a sealed file or a path under a read-only filesystem
    /// ([`super::posix_shell_volume::ShellVolume::is_read_only`]).
    ///
    /// What the utility performing a write reports the refusal as, so a write under a
    /// read-only mount is reported as the filesystem it is rather than as a path that is not
    /// there. A session whose tree is its own has such a path only where the caller declared
    /// the environment's storage read-only apart from some directories
    /// ([`ShellSession::writable_only_under`]); otherwise a path is a key of it.
    pub(super) fn tree_is_read_only(&self, path: &str) -> bool {
        let resolved = self.at(path);
        match self.volume.as_ref() {
            Some(volume) => volume.is_read_only(&resolved),
            None => self.outside_the_writable_directories(path),
        }
    }

    /// Whether the tree this session works over holds anything at `path` — a file, a
    /// directory, or (in a machine's tree) a device.
    pub(super) fn tree_holds(&self, path: &str) -> bool {
        match &self.volume {
            Some(volume) => volume.exists(&self.at(path)),
            None => self.tree_holds_file(path) || self.tree_holds_directory(path),
        }
    }

    /// Whether `path` is a FILE of the tree this session works over.
    pub(super) fn tree_holds_file(&self, path: &str) -> bool {
        match &self.volume {
            Some(volume) => volume.is_file(&self.at(path)),
            None => file_path(&self.at(path)).is_some_and(|path| self.files.contains_key(&path)),
        }
    }

    /// The absolute DIRECTORY the tree key `key` names — what a session that is IN a directory
    /// reports as the one it is in ([`Self::run_print_directory`]).
    ///
    /// A machine's tree is keyed by absolute paths already, so the key is the directory; an own
    /// tree the caller ROOTED is keyed relative to that root ([`Self::at`]), so the directory
    /// is the root and the key together.
    pub(super) fn directory_of(&self, key: &str) -> String {
        let root = match (self.volume.as_ref(), self.tree_root.as_ref()) {
            (None, Some(root)) => root.trim_end_matches('/'),
            _ => return key.to_string(),
        };
        if key.is_empty() {
            return if root.is_empty() {
                crate::posix_shell_volume::ROOT.to_string()
            } else {
                root.to_string()
            };
        }
        if key.starts_with('/') {
            // A path that resolved outside the root is no file of this tree, and its key is
            // the absolute path it resolved to.
            return key.to_string();
        }
        format!("{root}/{key}")
    }

    /// Whether `path` is a DIRECTORY of the tree this session works over.    ///
    /// A session's own tree keys a file by its whole path and holds no directory entry, so a
    /// directory of it is a path some file lies under — which is also as long as it exists
    /// for: removing the last file under it leaves no directory behind. Beside those, a
    /// directory a program MADE is one of them from the moment it was made
    /// ([`Self::tree_make_directories`]), and the tree's OWN ROOT — with every directory it
    /// is reached THROUGH — is one whatever the tree holds: it is the directory the program
    /// starts in, and a program may always name the directory it is in.
    pub(super) fn tree_holds_directory(&self, path: &str) -> bool {
        match &self.volume {
            Some(volume) => volume.is_directory(&self.at(path)),
            None => {
                let resolved = self.at(path);
                // `at` answers the EMPTY key for the root of a rooted own tree.
                if resolved.is_empty() && self.tree_root.is_some() {
                    return true;
                }
                if self.root_is_reached_through(&resolved) {
                    return true;
                }
                file_path(&resolved).is_some_and(|path| {
                    let under = format!("{path}/");
                    !self.files.contains_key(&path)
                        && (self.made_directories.contains(&path)
                            || self.files.keys().any(|held| held.starts_with(&under)))
                })
            }
        }
    }

    /// Whether the key `resolved` is a directory the tree's own ROOT is reached through — one
    /// of the absolute directories above it, which exist because the root does.
    ///
    /// A key outside the root keeps the absolute form it resolved to ([`Self::at`]), so this
    /// is what makes the walk up out of the root's own subdirectories land in a directory.
    fn root_is_reached_through(&self, resolved: &str) -> bool {
        let Some(root) = self.tree_root.as_deref() else {
            return false;
        };
        let above = resolved.trim_end_matches('/');
        !above.is_empty()
            && above.starts_with('/')
            && (root.trim_end_matches('/') == above
                || root.starts_with(&format!("{above}/")))
    }

    /// Make `path` a directory of the tree this session works over, with every directory
    /// above it, answering whether the tree now has it.
    ///
    /// In a session's own tree a path is a KEY, so a file may be written under `path` whether
    /// or not anything made it first — and the directory itself is RECORDED, so a program that
    /// makes one and then enters it or asks about it finds the directory it just made, as it
    /// does on a host. The only answer that is not success is a FILE already holding that
    /// path, or a tree already holding as many directories as it holds files
    /// ([`Bounds::files`]), which is the ceiling at that growth site — reached as the walk
    /// proceeds, so a path of very many components is refused before its ancestors are held
    /// rather than after — and a path of an environment whose storage is read-only there
    /// ([`Self::outside_the_writable_directories`]).
    pub(super) fn tree_make_directories(&mut self, path: &str) -> bool {
        let resolved = self.at(path);
        if let Some(volume) = self.volume.as_mut() {
            return volume.make_directories(&resolved);
        }
        if self.tree_holds_file(path) || self.outside_the_writable_directories(path) {
            return false;
        }
        let Some(key) = file_path(&resolved) else {
            // The root of the tree itself, which is there already.
            return true;
        };
        // Every directory above it is made too, which is what `mkdir -p` asks for. A key that
        // resolved outside the tree's root keeps the leading separator it carries, because
        // that is the key its own files are held under.
        let absolute = key.starts_with('/');
        let mut made: Vec<String> = Vec::new();
        let mut walked = String::new();
        for segment in key.split('/').filter(|segment| !segment.is_empty()) {
            // The ceiling BEFORE this ancestor is held, not after the whole path has been
            // walked: the components are the program's own text, so a path naming more of
            // them than the tree may hold costs this process the ancestors it may hold and
            // no more.
            if self
                .made_directories
                .len()
                .saturating_add(made.len())
                .saturating_add(1)
                > self.config.bounds.files
            {
                return false;
            }
            if walked.is_empty() {
                if absolute {
                    walked.push('/');
                }
            } else {
                walked.push('/');
            }
            walked.push_str(segment);
            if self.files.contains_key(&walked) {
                return false;
            }
            made.push(walked.clone());
        }
        self.made_directories.extend(made);
        true
    }

    /// Whether the tree this session works over has NO ROOM for the directory `path`: the
    /// filesystem it would lie in is at a bound of its own — how many directories it holds at
    /// once, or how deeply its directories nest
    /// ([`crate::posix_shell_volume::ShellVolume::has_no_room_for_directory`]) — rather than
    /// missing a directory above the path.
    ///
    /// What the utility that failed to make the directory asks to word its diagnostic: a
    /// filesystem with no room left answers `ENOSPC`, and a caller that cannot tell that from
    /// a parent that is not there cannot tell a storage limit from a mistyped path. A
    /// session's own tree answers the same question of its own ceiling ([`Bounds::files`],
    /// which is where a directory of it is held).
    pub(super) fn tree_has_no_room_for_directory(&self, path: &str) -> bool {
        let resolved = self.at(path);
        if let Some(volume) = self.volume.as_ref() {
            return volume.has_no_room_for_directory(&resolved);
        }
        let Some(key) = file_path(&resolved) else {
            return false;
        };
        let absolute = key.starts_with('/');
        let mut needed = 0_usize;
        let mut walked = String::new();
        for segment in key.split('/').filter(|segment| !segment.is_empty()) {
            if walked.is_empty() {
                if absolute {
                    walked.push('/');
                }
            } else {
                walked.push('/');
            }
            walked.push_str(segment);
            // A FILE holding one of the components is nothing to make a directory of, and no
            // want of room either.
            if self.files.contains_key(&walked) {
                return false;
            }
            needed = needed.saturating_add(1);
        }
        self.made_directories.len().saturating_add(needed) > self.config.bounds.files
    }

    /// Mount the filesystem `tree` at `path` in the tree this session works over, so every
    /// path under it is a path of that filesystem from now on.
    ///
    /// Only a session given a MACHINE's tree takes one: a session's own tree keys a file by
    /// the path a program named and has no directory to mount a filesystem over.
    pub(super) fn tree_mount(&mut self, path: &str, tree: ShellMountedTree) -> bool {
        let resolved = self.at(path);
        self.volume
            .as_mut()
            .is_some_and(|volume| volume.mount(&resolved, tree))
    }

    /// [`Self::tree_mount`] for a filesystem SHARED with other clients, which the mount waits
    /// for rather than failing because one of them was using it at that instant
    /// ([`crate::posix_shell_volume::ShellVolume::mount_waiting`]). A session holds no lock of
    /// such a filesystem: the tree it mounts one INTO is the session's own.
    pub(super) fn tree_mount_waiting(&mut self, path: &str, tree: ShellMountedTree) -> bool {
        let resolved = self.at(path);
        self.volume
            .as_mut()
            .is_some_and(|volume| volume.mount_waiting(&resolved, tree))
    }

    /// Take the filesystem mounted at `path` away again, answering whether one was mounted
    /// there.
    pub(super) fn tree_unmount(&mut self, path: &str) -> bool {
        let resolved = self.at(path);
        self.volume
            .as_mut()
            .is_some_and(|volume| volume.unmount(&resolved))
    }

    /// What is mounted AT `path` exactly in that tree, and `None` for a path that is not a
    /// mount point of it.
    pub(super) fn tree_mounted_at(&self, path: &str) -> Option<ShellMountFacts> {
        let resolved = self.at(path);
        self.volume.as_ref()?.mount_facts(&resolved).cloned()
    }

    /// What filesystem `path` lies ON in that tree, and `None` for a path on the machine's
    /// own storage.
    pub(super) fn tree_file_system_at(&self, path: &str) -> Option<ShellMountFacts> {
        let resolved = self.at(path);
        self.volume.as_ref()?.file_system_facts(&resolved).cloned()
    }

    /// Remove the file at `path` from the tree this session works over, answering whether
    /// there was one to remove.
    ///
    /// A file of an environment whose storage is READ-ONLY there is one no program of it
    /// removes either ([`Self::outside_the_writable_directories`]), so the file stays.
    pub(super) fn tree_remove_file(&mut self, path: &str) -> bool {
        let resolved = self.at(path);
        if let Some(volume) = self.volume.as_mut() {
            return volume.remove_file(&resolved);
        }
        if self.outside_the_writable_directories(path) {
            return false;
        }
        let Some(path) = file_path(&resolved) else {
            return false;
        };
        match self.files.remove(&path) {
            Some(contents) => {
                self.tree_bytes = self
                    .tree_bytes
                    .saturating_sub(contents.len().saturating_add(path.len()));
                true
            }
            None => false,
        }
    }

    /// Remove everything at or under `path` in the tree this session works over — the file it
    /// names, or the DIRECTORY it names with every entry beneath it — answering whether
    /// anything was removed.
    ///
    /// The whole-hierarchy sibling of [`Self::tree_remove_file`], which is what a removal asked
    /// to recurse performs. A MACHINE's tree takes the subtree away itself
    /// ([`crate::posix_shell_volume::ShellVolume::remove_tree`], which keeps what a program may
    /// not remove and the directories above it). A session's OWN tree keys a file by its whole
    /// path, so the subtree is every key at or under that path, together with the directories a
    /// program MADE there ([`Self::tree_make_directories`]) — and the tree's own ROOT is the
    /// tree rather than an entry of it, so it is never removed.
    ///
    /// A tree of an environment whose storage is READ-ONLY there keeps it all, exactly as a
    /// single file's removal does ([`Self::outside_the_writable_directories`]).
    pub(super) fn tree_remove_tree(&mut self, path: &str) -> bool {
        let resolved = self.at(path);
        if let Some(volume) = self.volume.as_mut() {
            return volume.remove_tree(&resolved);
        }
        if self.outside_the_writable_directories(path) {
            return false;
        }
        let Some(key) = file_path(&resolved) else {
            return false;
        };
        let under = format!("{key}/");
        let held: Vec<String> = self
            .files
            .keys()
            .filter(|held| held.as_str() == key || held.starts_with(under.as_str()))
            .cloned()
            .collect();
        let mut removed = false;
        for file in held {
            if let Some(contents) = self.files.remove(&file) {
                self.tree_bytes = self
                    .tree_bytes
                    .saturating_sub(contents.len().saturating_add(file.len()));
                removed = true;
            }
        }
        let made: Vec<String> = self
            .made_directories
            .iter()
            .filter(|made| made.as_str() == key || made.starts_with(under.as_str()))
            .cloned()
            .collect();
        for directory in made {
            self.made_directories.remove(&directory);
            removed = true;
        }
        removed
    }

    /// EVERY filesystem mounted into the tree this session works over, as
    /// `(mount point, what that mount reports)` — what a program that has to reach one of those
    /// filesystems THROUGH ITS OWNER asks ([`ProgramFiles::mounts`]).
    ///
    /// A session whose tree is its OWN takes no mount, so it reports none.
    pub(super) fn tree_mounts(&self) -> Vec<(String, ShellMountFacts)> {
        self.volume
            .as_ref()
            .map(ShellVolume::mounted_file_systems)
            .unwrap_or_default()
    }

    /// The names directly under the DIRECTORY `directory` of the tree this session works
    /// over (its root for the empty path), each once and in path order.
    ///
    /// A MACHINE's tree answers its own entry names
    /// ([`super::posix_shell_volume::ShellVolume::entry_names`]): it keeps a directory entry of
    /// its own, it holds devices, and a FILE of it is BYTES — so a file whose bytes are no text
    /// at all is an entry of that directory exactly as any other is, which is what a script that
    /// lists what it wrote and works over the names it gets back depends on.
    ///
    /// A session whose tree is its OWN keys a file by its whole path and holds no entry of its
    /// own for a directory, so a name there is either a file directly under that path or the
    /// first segment of a deeper file's path, which is what makes it a directory.
    pub(super) fn tree_entry_names(&self, directory: &str) -> Vec<String> {
        if let Some(volume) = self.volume.as_ref() {
            return volume.entry_names(&self.at(directory));
        }
        let resolved = self.at(directory);
        let held = resolved.trim();
        let held = held.strip_prefix("./").unwrap_or(held);
        let prefix = match held {
            "" | "." | "/" => String::new(),
            named => format!("{}/", named.trim_end_matches('/')),
        };
        let mut names: Vec<String> = Vec::new();
        for (path, _) in self.tree_files() {
            let Some(relative) = path.strip_prefix(prefix.as_str()) else {
                continue;
            };
            let relative = relative.strip_prefix('/').unwrap_or(relative);
            let name = relative.split('/').next().unwrap_or(relative).to_string();
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
        // A directory a program MADE is an entry of the directory it made it in, even while
        // nothing has been written into it yet ([`Self::tree_make_directories`]).
        for made in &self.made_directories {
            let Some(relative) = made.strip_prefix(prefix.as_str()) else {
                continue;
            };
            let relative = relative.strip_prefix('/').unwrap_or(relative);
            let name = relative.split('/').next().unwrap_or(relative).to_string();
            if !name.is_empty() && !names.contains(&name) {
                names.push(name);
            }
        }
        names.sort();
        names
    }

    /// The PATHNAMES of the tree this session works over that `pattern` matches, sorted — the
    /// fields a word carrying a shell pattern expands to.
    ///
    /// "The word shall be replaced with … the pathnames that match the pattern", and an empty
    /// answer is a pattern that matched none, which leaves the word as the program wrote it
    /// ("if the pattern does not match any existing filenames … the word shall be left
    /// unchanged"). `None` is a pattern this session does not match at all — one whose walk would
    /// go past [`MOST_MATCHED_PATHNAMES`] or [`MOST_PATHNAME_MATCH_STEPS`] — which is a word with
    /// no expansion, so the command carrying it does not run.
    ///
    /// The walk is directory by directory, as the expansion is specified: each component of the
    /// pattern is matched against the NAMES the tree holds under what the components before it
    /// reached ([`crate::posix_shell_pathnames::component_matches`]), and a component that is no
    /// pattern is descended into only where the tree holds it — so every pathname answered is
    /// one the tree really holds. A component the walk reached nothing for ends it, because
    /// nothing below a directory the tree does not hold can match. Nothing of the host is listed:
    /// the names come from the tree this session was handed, and a relative pattern is resolved
    /// against the directory the session is in exactly as any other path a program names is
    /// ([`Self::at`]).
    ///
    /// A component the comparison does not READ — one carrying a bracket expression, which that
    /// comparison answers `None` for — matches no name here. The word carrying it is then left
    /// exactly as the program wrote it, which is the answer the expansion gives any pattern that
    /// matches nothing: the command still runs, and the utility it belongs to reports the path
    /// the program itself named rather than one this walk chose for it.
    pub(super) fn tree_pathname_matches(&self, pattern: &str) -> Option<Vec<String>> {
        let (absolute, components) = crate::posix_shell_pathnames::pattern_components(pattern);
        // Where the walk starts: the ROOT for an absolute pattern, and the directory the
        // session resolves a relative path against for every other one.
        let mut reached: Vec<String> = vec![if absolute { "/".to_string() } else { String::new() }];
        // What this one pattern may spend on comparing names, charged per name examined: how
        // many components a word carries and how many names each step reaches are both the
        // caller's to choose, so the walk is bounded by their PRODUCT and not by either alone.
        let mut steps = MOST_PATHNAME_MATCH_STEPS;
        for component in components {
            if reached.is_empty() {
                break;
            }
            let mut next: Vec<String> = Vec::new();
            for held in &reached {
                if crate::posix_shell_pathnames::is_pattern(component) {
                    for name in self.tree_entry_names(held) {
                        steps = steps.checked_sub(1)?;
                        // `Some(true)` is a name this component matches; `Some(false)` and the
                        // `None` of a component the comparison does not read are both names it
                        // does not reach (see this method's own documentation).
                        if crate::posix_shell_pathnames::component_matches(component, &name)
                            == Some(true)
                        {
                            next.push(entry_under(held, &name));
                        }
                    }
                    continue;
                }
                // A component that spells a name is descended into when the tree holds it, so a
                // pattern whose directories are not there matches nothing rather than naming a
                // path that does not exist.
                steps = steps.checked_sub(1)?;
                let path = entry_under(held, component);
                if self.tree_holds(&path) {
                    next.push(path);
                }
            }
            if next.len() > MOST_MATCHED_PATHNAMES {
                return None;
            }
            reached = next;
        }
        let mut matched: Vec<String> = reached
            .into_iter()
            .filter(|path| !path.is_empty() && self.tree_holds(path))
            .collect();
        matched.sort();
        matched.dedup();
        Some(matched)
    }
}

/// How many pathnames ONE pattern of a program may expand to, which is also how many entries one
/// step of that walk may reach.
///
/// THIS NUMBER IS THE EMULATOR'S: the pattern is a caller's own word, so what matching it can
/// cost is bounded here. Far above the files any tree a session of this workspace works over
/// holds for one directory ([`Bounds::files`] is 256 for a session's own tree) and far below
/// what listing them costs this process; a pattern past it is one the session does not match,
/// which is a word with no expansion rather than a command performed over a clipped set of
/// pathnames.
const MOST_MATCHED_PATHNAMES: usize = 1_024;

/// How many NAMES one pattern's walk may examine in total, charged per comparison.
///
/// The emulator's number too, and the one that bounds the walk's whole cost: a word carries as
/// many components as the caller wrote and each step reaches as many names as the tree holds, so
/// what one expansion can spend is the product of the two. A pattern that runs past it is one
/// this session does not match. Wide enough for every directory of the largest tree a session
/// here works over, matched at every depth such a tree has.
const MOST_PATHNAME_MATCH_STEPS: usize = 100_000;

/// The path of the entry `name` directly under `held`, with the one separator between them: the
/// name itself where `held` is the directory a relative path is resolved against (which a
/// session's own tree spells as no prefix at all), and `held/name` otherwise.
fn entry_under(held: &str, name: &str) -> String {
    if held.is_empty() {
        return name.to_string();
    }
    if held.ends_with('/') {
        return format!("{held}{name}");
    }
    format!("{held}/{name}")
}
