// SPDX-License-Identifier: CC0-1.0

//! Where a comment on a comparison is ANCHORED: the `location` a request names, and the
//! anchor that location resolves to.
//!
//! A comment is posted against a place in a comparison — a file, and within it a line on
//! one side — so both readings live together: what makes a named location unusable
//! ([`CommentLocationProblem`]), the canonical form of one that is usable
//! ([`normalized_comment_location`]), and what makes an anchor unreachable in the
//! comparison it was named for ([`CommentAnchorProblem`], [`comment_anchor`]). One place
//! each, so the operation that posts a comment and the operations that read comments back
//! cannot disagree about which locations a comparison admits.

use super::*;

/// Why the `location` a comment names is not a place in a comparison.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentLocationProblem {
    /// The location anchors to a LINE and carries only one half of that anchor —
    /// a position with no side of the comparison, or a side with no position:
    /// `InvalidFileLocationException`, carrying the name of the member that was
    /// not provided ([`LINE_ANCHOR_SIDE_MEMBER`],
    /// [`LINE_ANCHOR_POSITION_MEMBER`]).
    HalfAnchored(&'static str),
    /// The location names no FILE: a position or a portion of the comparison with no
    /// `filePath` at all, or a `filePath` that is empty once its leading separators
    /// are removed and so addresses no entry of a tree. Either way the location
    /// addresses no file to comment on: `PathRequiredException`.
    PathRequired,
    /// `InvalidPathException`, carrying the path as the request spelled it.
    InvalidPath(String),
    /// A `relativeFileVersion` outside [`RELATIVE_FILE_VERSION_BEFORE`] and
    /// [`RELATIVE_FILE_VERSION_AFTER`]: `InvalidRelativeFileVersionEnumException`.
    RelativeFileVersion(String),
    /// A position below the first line: `InvalidFilePositionException`.
    FilePosition,
}

impl CommentLocationProblem {
    /// What the refusal says, worded here once for every operation that places a
    /// comment. Each text is the one CodeCommit words the code the case raises with,
    /// naming nothing from the request but the value at fault where the wording has
    /// a variable part for it.
    pub fn message(&self) -> String {
        match self {
            // The member whose absence left the line anchor half-specified, then
            // the fixed text CodeCommit words that absence with.
            Self::HalfAnchored(member) => format!("{member} is not provided"),
            Self::PathRequired => COMMENT_PATH_REQUIRED_MESSAGE.to_string(),
            Self::InvalidPath(file_path) => invalid_path_message(file_path),
            // Worded (naming the two accepted values, and nothing from the
            // request) in the one place this crate words this code.
            Self::RelativeFileVersion(_) => {
                INVALID_RELATIVE_FILE_VERSION_ENUM_MESSAGE.to_string()
            }
            Self::FilePosition => INVALID_FILE_POSITION_MESSAGE.to_string(),
        }
    }
}

/// The place a comment is posted at, as this service HOLDS it, or why the request
/// names no such place.
///
/// The file path is reduced to the form a git tree holds (as `GetFile` does), so
/// the same file is the same location however it is spelled. A location naming
/// nothing at all places the comment nowhere, so it is the same as leaving the
/// optional member out. Every operation that posts a comment normalizes its
/// location here, so they cannot disagree about where a comment sits.
pub fn normalized_comment_location(
    location: Option<Location>,
) -> Result<Option<Location>, CommentLocationProblem> {
    let mut location =
        location.filter(|location| location_key(Some(location)) != (None, None, None));
    let Some(place) = location.as_mut() else {
        return Ok(None);
    };
    // A location that names a position or a portion of the comparison but no file
    // at all names no place in it.
    if place.file_path.is_none()
        && (place.file_position.is_some() || place.relative_file_version.is_some())
    {
        return Err(CommentLocationProblem::PathRequired);
    }
    if let Some(file_path) = place.file_path.as_deref() {
        place.file_path = Some(match normalize_path(file_path) {
            Ok(path) => path,
            Err(PathProblem::Missing) => return Err(CommentLocationProblem::PathRequired),
            Err(PathProblem::Invalid) => {
                return Err(CommentLocationProblem::InvalidPath(file_path.to_string()))
            }
        });
    }
    // `RelativeFileVersionEnum` is an enum, so a value outside it is already
    // refused at the boundary; this keeps the invariant explicit for every caller.
    if let Some(version) = place.relative_file_version.as_deref() {
        if version != RELATIVE_FILE_VERSION_BEFORE && version != RELATIVE_FILE_VERSION_AFTER {
            return Err(CommentLocationProblem::RelativeFileVersion(
                version.to_string(),
            ));
        }
    }
    // A line number starts at 1, so a position below that names no line.
    if place.file_position.is_some_and(|position| position < 1) {
        return Err(CommentLocationProblem::FilePosition);
    }
    // A comment anchors either to a whole FILE (a path alone) or to a LINE of one
    // portion of the comparison, and a line is named by BOTH halves: a position
    // with no portion names a line of neither version, and a portion with no
    // position names no line of the one it does name. Either half on its own is
    // refused before anything is written, so no comment is stored at a place
    // neither portion of the comparison can render.
    match (place.file_position, place.relative_file_version.as_deref()) {
        (Some(_), None) => {
            return Err(CommentLocationProblem::HalfAnchored(LINE_ANCHOR_SIDE_MEMBER))
        }
        (None, Some(_)) => {
            return Err(CommentLocationProblem::HalfAnchored(
                LINE_ANCHOR_POSITION_MEMBER,
            ))
        }
        _ => {}
    }
    Ok(location)
}

/// Why a comment cannot be anchored in the comparison its request names: the
/// portion of the comparison it names holds no such file.
///
/// Why a comment cannot be anchored in the comparison its request names.
///
/// A comment is placed on the file as ONE portion of the comparison holds it, so the
/// fault is read off the portion the request named: a portion that does not hold a
/// path the OTHER portion does (a file added or deleted between the two commits, and
/// the before portion of a comparison that has no before commit) is a comment on the
/// wrong portion, and the remedy a caller is given is the other one; a path NEITHER
/// commit carries is a path the comparison does not know at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentAnchorProblem {
    /// `InvalidRelativeFileVersionEnumException`, naming the portion the request
    /// asked for.
    FileAbsentFromVersion { version: String },
    /// `PathDoesNotExistException`, naming the path the comparison was searched for.
    PathDoesNotExist { file_path: String },
    /// The path names a FOLDER of the comparison rather than a file in it, so it
    /// addresses no file to comment on: `PathRequiredException`, worded as every
    /// comment location that names no file is
    /// ([`COMMENT_PATH_REQUIRED_MESSAGE`]).
    PathIsAFolder,
}

impl CommentAnchorProblem {
    /// What the refusal says, worded here once for every operation that anchors a
    /// comment: for a comment on the wrong portion, the fixed text whose one
    /// variable part is that portion's name as the request spelled it; for a path
    /// the comparison does not know, the fixed text whose one variable part is the
    /// path that was asked for.
    pub fn message(&self) -> String {
        match self {
            Self::FileAbsentFromVersion { version } => format!(
                "You can only comment on existing files. You attempted to comment on a file that \
                 does not exist in this portion of the comparison between commits: {version}. \
                 Either the file has been deleted, or has not been added to the repository at the \
                 time of this commit. Try commenting on the file in the other commit portion of \
                 the comparison."
            ),
            // The path the comparison does not hold, then the fixed text CodeCommit
            // words that code with: the requested path is the one variable part, and
            // the only thing that tells a caller WHICH path was rejected.
            Self::PathDoesNotExist { file_path } => format!(
                "The following file was not found or does not exist: {file_path}. Make sure that \
                 the file name is correct and that you provided the full path to the file."
            ),
            // A folder is not a place a comment can go, and what the refusal asks
            // for is a file: the same fixed text every location that names no file
            // is refused with, naming nothing from the request.
            Self::PathIsAFolder => COMMENT_PATH_REQUIRED_MESSAGE.to_string(),
        }
    }
}

/// The blobs a comment is anchored to, as `(beforeBlobId, afterBlobId)`: the
/// commented file's blob in each side of the comparison, read out of the two
/// commits' stored tree snapshots.
///
/// A comment that names no file is anchored to no blob, so both are absent. The
/// version the comment is ON — `relativeFileVersion`, which defaults to the after
/// side of the comparison — is the one whose stored blob has to hold the path. The
/// `filePosition` is NOT judged against that blob's content: a line number is only
/// required to be a line number (see [`CommentLocationProblem::FilePosition`]), so a
/// position past the file's last line anchors the comment just the same and is
/// reported back unchanged.
///
/// Both commits are assumed to be commits this repository holds: a caller checks
/// that first, because the error it answers for a commit the repository never had
/// is its own.
pub fn comment_anchor(
    repository: &Repository,
    before_commit_id: Option<&str>,
    after_commit_id: &str,
    location: Option<&Location>,
) -> Result<(Option<String>, Option<String>), CommentAnchorProblem> {
    let Some(file_path) = location.and_then(|location| location.file_path.as_deref()) else {
        return Ok((None, None));
    };
    let entry_in = |commit_id: &str| {
        repository
            .commits
            .get(commit_id)
            .and_then(|commit| commit.files.get(file_path))
            .cloned()
    };
    let before_entry = before_commit_id.and_then(entry_in);
    let after_entry = entry_in(after_commit_id);

    let version = location
        .and_then(|location| location.relative_file_version.clone())
        .unwrap_or_else(|| RELATIVE_FILE_VERSION_AFTER.to_string());
    // The path has to be one the COMMENTED portion of the comparison holds: a
    // comment is placed on the file as that portion holds it, and a comparison with
    // no before commit has no before portion to hold it at all. Which refusal it is
    // depends on the other portion: a file the other portion does hold exists in the
    // comparison and was added or deleted between the two commits, so the remedy is
    // that other portion; a path neither commit carries is one the comparison does
    // not know.
    let commented = if version == RELATIVE_FILE_VERSION_BEFORE {
        before_commit_id.and(before_entry.as_ref())
    } else {
        after_entry.as_ref()
    };
    if commented.is_none() {
        // A path that is a FOLDER of either side's tree names a directory rather
        // than a file, and a comment sits on a file: the location addresses no
        // place a comment can go, which is the same refusal as a location that
        // names no file at all, rather than a path the comparison does not know.
        let holds_a_folder = |commit_id: &str| {
            repository
                .commits
                .get(commit_id)
                .is_some_and(|commit| holds_folder(&commit.files, file_path))
        };
        let folder_in_comparison = holds_a_folder(after_commit_id)
            || before_commit_id.is_some_and(holds_a_folder);
        return Err(if before_entry.is_some() || after_entry.is_some() {
            CommentAnchorProblem::FileAbsentFromVersion { version }
        } else if folder_in_comparison {
            CommentAnchorProblem::PathIsAFolder
        } else {
            CommentAnchorProblem::PathDoesNotExist {
                file_path: file_path.to_string(),
            }
        });
    }
    Ok((
        before_entry.map(|entry| entry.blob_id),
        after_entry.map(|entry| entry.blob_id),
    ))
}
