# Git workspaces

English | [简体中文](git-support.zh-CN.md)

Open an existing Git working tree using the workspace picker. In Checkout, choose Git to clone a repository, or leave its URL empty to initialize the destination. SVN workspace records and behavior remain compatible. Git uses the existing workspace, commit, update, Properties, timeline, diff and conflict screens through a backend adapter. Their layout and selection, pagination, result and dialog flows remain shared. SVN property editing is hidden for Git, while general file metadata and applicable file actions stay in the original Properties page.

The existing toolbar keeps Stash and Trace in the same positions. Git uses the same application patch stash and paginated file-history pages.

## Application stashes

New Git stash records save both the selected working patch and its staged delta before hiding any content. Hiding and restoring preserve other paths and unselected hunks, including a different staged and working version of the same file. An index or patch conflict stops the operation and retains the stored record and source content.

If selected hunks cover only part of one indivisible staged edit, creation is refused before changes are hidden; selecting the complete edit avoids that ambiguity. A staged binary or mode-only change without a text hunk cannot be partially stashed through the text selection. Untracked binary files use the existing bounded binary capture instead. Older stash records lack staged metadata and retain their original patch behavior; their former index/worktree split cannot be reconstructed.

Worktree and index updates are separate steps. Cancellation cleans up StoneSVN's temporary index lock. After process termination, the next stash operation recognizes only StoneSVN's own orphan lock, validates the stored forward or inverse patch and can finish an already-applied half. Other tools' locks and incompatible new content require review; they are not overwritten. The stash record remains saved until a successful pop.

## Commit and upload

Select changed files and enter a message, then choose **Commit and upload**. StoneSVN builds a private index from HEAD and the selected working-tree files. Existing staging outside that selection is preserved and excluded. Selecting a rename includes its source deletion. Select the project root in the existing Properties page to edit the remote URL, tracking branch and commit author. Apply installs those local configuration changes atomically; it does not fetch, commit or upload. Blank author fields fall back to global settings. Branch switching and creation have separate buttons and require a clean worktree with no pending upload or recovery. Unapplied settings are kept as session drafts, and an external configuration change requires review before saving.

A successful result requires the server to confirm the exact submitted commit. Upload failures retain the commit ID, original server ID, selected files and destination in the repository's Git metadata. **Retry upload** sends that same commit without creating another one. The pending range is visible. An externally changed HEAD, tracking destination or remote URL blocks automatic upload. Pre-existing local commits created outside StoneSVN are not silently included: HEAD must initially match the server. A new remote branch may start from history already accepted on another branch of that server; unrelated unpublished local commits still block submission.

Updates fetch and merge the tracking branch without rebasing or force pushing. A pending StoneSVN commit can be merged with concurrent remote changes and uploaded after review. Local tracked changes, staging and untracked files are protected with a uniquely named stash before merging. Recovery stashes are deliberately retained. A conflicting stash application follows Git's standard stage-2/stage-3 meanings: stage 2 is the updated worktree, stage 3 is the stashed local content. The shared conflict UI normalizes both whole-file sides and individual marker blocks so Local always means the user's protected changes. After resolution, continuing restores the original staging boundary against the updated HEAD; unrelated unstaged files remain unstaged. If index recovery fails, the journal and stash remain available for retry or explicit review.

## Conflicts and recovery

Open a conflicted file in the existing comparison editor, review the result and apply it, then continue the update. A token prevents overwriting externally changed conflict content. Binary conflicts and more complex changes require an external editor before marking them resolved.

Abort during a merge restores the pre-update branch and protected local changes. Abort after local-change restoration has conflicted first archives current conflict edits and the index under `stonesvn-abort-*` in Git metadata, then restores the original branch and stash. Extra untracked files are restored when their destinations are free; collisions remain in the backup. An unexpected external commit blocks automatic abort.

A process interruption during protection can recover its uniquely identified stash. An interruption during stash application requires explicit review rather than applying the stash again blindly. The original stash remains available for manual recovery. Do not remove recovery stashes or `stonesvn-state.json` until recovery is complete.

## Git runtime

Startup and SVN operations do not probe or download Git. Only Git workspace operations inspect the configured executable, real system executables and the installed cache, in that order. On macOS, `/usr/bin/git` is excluded to avoid triggering the developer-tools installer; installed developer-tool binaries can be used directly.

When Git is unavailable, the setup panel offers a published [GitHub Desktop dugite-native bundle](https://github.com/desktop/dugite-native/releases/tag/v2.56.1) for the application platform and architecture, retry, a custom executable, or offline import of the exact corresponding `.tar.gz`. Sources and SHA256 values are pinned in `src-tauri/src/git/runtime-sources.json`. No guessed download URL or administrator installation is used. Cancelling leaves SVN available.

Bundles install in a versioned `git-runtime` directory inside Tauri's application data directory. SHA256, archive paths and executable validation precede an atomic active-pointer switch. A failed install preserves the active runtime. The system PATH is not modified; Windows helper directories are scoped to each Git child process. Runtime maintainers can refresh the manifest from actual GitHub release assets with:

```sh
node scripts/update-git-runtime-sources.cjs v2.56.1
```

## Validation and initial limits

`cargo test --manifest-path src-tauri/Cargo.toml git::` uses real temporary working trees and bare remotes, including server-side rejection hooks. The runtime installation test is opt-in because it requires the platform bundle:

```sh
STONESVN_GIT_RUNTIME_ARCHIVE=/path/to/platform.tar.gz cargo test --manifest-path src-tauri/Cargo.toml pinned_runtime_offline -- --ignored --nocapture
```

The first implementation supports ordinary working trees and local branches. It does not provide submodule management, Git LFS management, a manual staging UI, force push, or history rewriting. Credentials use existing Git credential helpers or SSH configuration; terminal authentication prompts are disabled. Commit construction honors configured signing but does not execute pre-commit/commit-msg hooks; server and pre-push hooks still run. Server verification currently requires a single identical fetch and push URL. Ignored files are never overwritten by merges; a collision requires manual review. History uses the existing pagination and author/date/message filters, with full Git object IDs carried through the shared data model. Automated packaging or local tests do not establish native installation, authentication and startup acceptance on every supported OS.
