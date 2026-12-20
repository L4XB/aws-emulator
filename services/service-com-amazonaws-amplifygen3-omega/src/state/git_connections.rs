// SPDX-License-Identifier: CC0-1.0

//! The Git provider accounts this AWS account is connected to, and the repository contents
//! the operations that read a connected repository answer from.
//!
//! A connection is the account-level grant a caller makes to one GitHub or GitLab account
//! ("Lists the GitHub and GitLab accounts that are connected to your AWS account in this
//! Region", `smithy_query query="operation" operation="ListGitConnections"`), so it is
//! addressed by the pair the read operations carry: the `GitProvider` and the `Owner`
//! "account that the Git connection is for". Each connection holds the repositories that
//! account exposes, each repository the branches it has, and each branch the files on it —
//! the tree `GetFile` and `GetFolder` read, in the one place both read it from, so the two
//! cannot report one repository differently.
//!
//! Nothing here is derived from a request: a read of a provider+owner this store holds no
//! connection for is the `GitConnectionDisconnectedException` (HTTP 409) the model declares
//! for exactly that state ("The Git connection doesn't exist, or the Git provider no longer
//! accepts its access"), which is what an account that has authorized no provider sees.

use std::collections::BTreeMap;

/// `GitProvider`'s value for GitHub (`smithy_query shape=GitProvider`, whose values are
/// `GITHUB` and `GITLAB`).
pub const GIT_PROVIDER_GITHUB: &str = "GITHUB";

/// `GitProvider`'s value for GitLab.
pub const GIT_PROVIDER_GITLAB: &str = "GITLAB";

/// The largest file a read of a connected repository serves, in bytes: "Files can be up to
/// 1 MiB" (`smithy_query query="doc",shape="GetFile"`). A larger file is refused rather
/// than truncated, because a truncated file would read as the file's contents.
pub const MAX_FILE_BYTES: usize = 1024 * 1024;

/// One connected Git provider account, as the operations that read it report it.
#[derive(Debug, Clone, Default)]
pub struct GitConnection {
    /// The `GitProvider` the connection is to, one of [`GIT_PROVIDER_GITHUB`] and
    /// [`GIT_PROVIDER_GITLAB`].
    pub provider: String,
    /// "The account that the Git connection is for. The value depends on the provider: For
    /// GitHub, specify the user or organization name. For GitLab, specify the user name."
    pub owner: String,
    /// The repositories that account exposes, keyed by the full path the provider addresses
    /// each by ("The full path of the repository in the Git provider, for example
    /// my-org/my-app"). A `BTreeMap`, so a listing of them walks one total order.
    pub repositories: BTreeMap<String, GitRepository>,
}

impl GitConnection {
    /// A connection to `owner`'s account at `provider`, holding no repositories yet.
    pub fn new(provider: &str, owner: &str) -> Self {
        Self {
            provider: provider.to_string(),
            owner: owner.to_string(),
            repositories: BTreeMap::new(),
        }
    }

    /// The repository `repository_path` addresses within this connection.
    pub fn repository(&self, repository_path: &str) -> Option<&GitRepository> {
        self.repositories.get(repository_path)
    }
}

/// One repository of a connected account.
#[derive(Debug, Clone, Default)]
pub struct GitRepository {
    /// The full path the provider addresses it by, and the key it is stored under.
    pub repository_path: String,
    /// The branches it has, keyed by branch name, in one total order for the same reason as
    /// [`GitConnection::repositories`].
    pub branches: BTreeMap<String, GitBranch>,
}

impl GitRepository {
    /// A repository at `repository_path` with no branches yet.
    pub fn new(repository_path: &str) -> Self {
        Self {
            repository_path: repository_path.to_string(),
            branches: BTreeMap::new(),
        }
    }

    /// The branch `branch` addresses within this repository.
    pub fn branch(&self, branch: &str) -> Option<&GitBranch> {
        self.branches.get(branch)
    }
}

/// One branch of one repository: the files it holds.
#[derive(Debug, Clone, Default)]
pub struct GitBranch {
    /// The files on the branch, keyed by "the path of the file, relative to the root of the
    /// repository, for example package.json", each holding that file's bytes. A `BTreeMap`,
    /// so a folder listing walks one total order over the paths.
    pub files: BTreeMap<String, Vec<u8>>,
}

impl GitBranch {
    /// The bytes of the file at `file_path` on this branch.
    pub fn file(&self, file_path: &str) -> Option<&[u8]> {
        self.files.get(file_path).map(Vec::as_slice)
    }
}

/// The key a connection is stored and addressed under: the provider and the account it is
/// for, which is the pair every operation that reads a connected repository carries.
///
/// Stated once here rather than built at each call site, so a write and a read cannot key
/// one connection differently.
pub fn git_connection_key(provider: &str, owner: &str) -> (String, String) {
    (provider.to_string(), owner.to_string())
}

/// The Git object ID of a file's contents — "the Git object ID (blob SHA) of the file's
/// contents. It changes whenever the file's contents change" (`smithy_query
/// query="operation" operation="GetFile"`, member `Sha`).
///
/// Git's own object name for those bytes, from the one statement of it this workspace keeps
/// ([`::service_common::git_object_name::blob_object_name`]): a content address, so the same
/// contents always have the same id and different contents do not. It authenticates nothing.
pub fn git_blob_object_id(contents: &[u8]) -> String {
    ::service_common::git_object_name::blob_object_name(contents)
}

/// The provider's name as AWS writes it in prose, for the enum value the wire carries:
/// "The Git provider. Supported providers are GitHub and GitLab" (`smithy_query
/// shape=GitProvider`), whose values are `GITHUB` and `GITLAB`.
///
/// A value outside the enum cannot reach a handler — the boundary refuses it — so a value
/// this does not know is written as it arrived rather than hidden.
pub fn git_provider_display_name(provider: &str) -> &str {
    match provider {
        GIT_PROVIDER_GITHUB => "GitHub",
        GIT_PROVIDER_GITLAB => "GitLab",
        other => other,
    }
}

/// The `GitConnectionDisconnectedException` message for a provider account this store holds
/// no connection to: the sentence AWS words for that state, naming the provider the request
/// asked about.
pub fn git_connection_disconnected_message(provider: &str) -> String {
    let provider = git_provider_display_name(provider);
    format!(
        "The connection to your {provider} account is disconnected or the token has been \
         revoked. Reconnect your {provider} account and try again."
    )
}

/// The `ValidationException` message for a repository path the connected account exposes no
/// repository at.
pub fn repository_not_found_message(provider: &str, owner: &str, repository_path: &str) -> String {
    let provider = git_provider_display_name(provider);
    format!("Repository '{repository_path}' was not found in the {provider} account '{owner}'.")
}

/// The `ValidationException` message for a branch a repository does not have.
pub fn branch_not_found_message(repository_path: &str, branch: &str) -> String {
    format!("Branch '{branch}' was not found in repository '{repository_path}'.")
}

/// The `ValidationException` message for a path a branch holds no file at.
pub fn file_not_found_message(repository_path: &str, branch: &str, file_path: &str) -> String {
    format!(
        "File '{file_path}' was not found in branch '{branch}' of repository \
         '{repository_path}'."
    )
}

/// The `ValidationException` message for a file past the size a read of a connected
/// repository serves ([`MAX_FILE_BYTES`]).
pub fn file_too_large_message(file_path: &str, size: usize) -> String {
    format!(
        "File '{file_path}' is {size} bytes. Files up to {MAX_FILE_BYTES} bytes can be read \
         from a repository. To view larger files, use your Git provider."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the reported id is git's own object name for the file's contents, so contents
    /// that differ anywhere have different ids and equal contents have equal ids whatever
    /// the file is called.
    ///
    /// The expected names are git's own, as `git hash-object` reports them for these two
    /// payloads — the independent oracle the reported id is checked against.
    #[test]
    fn the_blob_id_is_gits_object_name_for_the_contents() {
        for (case, contents, expected) in [
            ("empty contents", &b""[..], "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"),
            ("one line", &b"hello\n"[..], "ce013625030ba8dba906f756967f9e9ca394464a"),
        ] {
            let actual = git_blob_object_id(contents);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected blob id {expected}, got {actual}"
            );
        }
        // A byte changed anywhere changes the id: a content address, not a length.
        assert_ne!(
            git_blob_object_id(b"hello\n"),
            git_blob_object_id(b"hellp\n"),
            "case \"one byte changed\": two different contents must not share one blob id"
        );
    }
}
