# StoneSVN user guide

English | [简体中文](user-guide.zh-CN.md)

Applies to the current 1.2.1 source. Updated: 2026-11-22. Older releases may have a different interface.

This guide covers checkout, reviewing changes, committing, updating, and browsing history for code, documents, and other SVN-managed files. No implementation knowledge is required.

## Contents

- [Getting started](#getting-started)
- [Interface overview](#interface-overview)
- [Manage workspaces](#manage-workspaces)
- [Understand file status](#understand-file-status)
- [Commit changes](#commit-changes)
- [Get remote updates](#get-remote-updates)
- [Compare changes](#compare-changes)
- [Browse commit history](#browse-commit-history)
- [Stash unfinished changes](#stash-unfinished-changes)
- [File and folder history](#file-and-folder-history)
- [Settings and display](#settings-and-display)
- [Troubleshooting](#troubleshooting)
- [Feature boundaries](#feature-boundaries)

## Getting started

### Prepare StoneSVN and SVN

Download the appropriate [StoneSVN installer](https://github.com/firzen/StoneSVN/releases) and start the application. Official installers include SVN. Keep SVN Executable blank to use bundled SVN with system fallback, or enter the path to a specific executable. Prepare the repository URL and required access permissions before connecting.

### Open an existing local project

Select Add Local Copy and choose an SVN working copy, normally the project root containing `.svn`, such as `D:\projects\eagle`. Opening a normal folder does not turn it into a working copy. Older versions call this action Open Workspace.

### Organize working copies

From v1.6.0, use the folder-plus button beside the sidebar search field to create a single-level group. Group menus support renaming, reordering and deletion. Deleting a group moves its working copies to Ungrouped without deleting local files. Existing working copies start in Ungrouped and keep their order.

Right-click a working copy to edit its display name or move it to a group. Leave the display name empty to restore the folder name. Move Up/Down and dragging reorder working copies within a group. Search matches display names and full paths, temporarily reveals matching groups, and restores their saved collapse state when cleared. These preferences are stored locally; folder names and SVN paths are unchanged.

### Check out a project

Select Add Remote Copy to open Checkout:

| Field | Value |
| --- | --- |
| Repository URL | The team's address, such as `https://svn.example.com/repo/trunk`. |
| Destination | A dedicated local directory, preferably new. |
| Revision | Empty for the latest revision, or a historical revision number. |

- Track SVN checkout and update phases, elapsed time, file paths and counts by action. The list retains the latest 2,000 notifications and counts every notification.
- Scroll up to pause automatic scrolling. Select Jump to latest to resume. Recent entries remain available after cancellation or failure.
- Right-click a project and select Copy URL to copy its working copy’s SVN URL to the system clipboard.
- Paste a repository URL and enter a destination to start checkout directly. Browse remains available for selecting a subdirectory.

Start checkout and wait for the result. On failure, read the error before checking the URL, permissions, network, and destination. Checkout retrieves files; opening a workspace uses files already checked out.

From v1.5.1, Checkout, Update, and Commit show status, elapsed time, and Cancel, including connection checks. Cancel stops the SVN process without undoing completed changes. Inspect the working copy after interruption and the log before retrying a cancelled commit. Checkout locks its form and Reset while running, then opens the destination chosen when the task started.

### Make your first commit

1. Open the workspace and obtain remote changes in Update.
2. Edit files in your editor.
3. Return to StoneSVN, refresh, and select files to inspect diffs.
4. Open Commit, verify the selected scope, and write a message.
5. Commit, then inspect the output and refreshed file list on the same page. Open Workspace as needed to check remaining changes.

For a change only to `trunk/app.ini`, select that file and describe the configuration fix. Leave unrelated unfinished edits local.

## Interface overview

The screenshots show the 1.12.0 Vue development interface with fictional data, captured at 1440 × 900 on 2026-12-25. Paths, revisions, and diffs are examples, not real repositories. They use the English locale, matching the instructions.

![Light workspace and diff](images/screenshots/en-workspace-light.png)

![The same workspace in dark theme](images/screenshots/en-workspace-dark.png)

| Area | Purpose |
| --- | --- |
| Project sidebar | Add local/remote copies and switch working copies. |
| Top toolbar | Workspace, Timeline, Properties, Update, Commit, Stash, Refresh, Open With, Settings, and language. |
| Status list | Filter local file states and select a diff. |
| Diff panel | Review changes and addition/deletion counts. |
| Status bar | Identify the current workspace and related status. |

In narrow windows, navigation can scroll horizontally and file/diff panels stack vertically. Selected files use background highlighting; keyboard-focused controls have a separate focus indicator.

## Manage workspaces

Switch between added paths in the project sidebar. Confirm the directory first, particularly when one repository has multiple working copies. Local edits do not synchronize between working copies; committed content becomes available through Update.

Open With provides file-manager, VS Code, and terminal actions when those programs are installed. File context menus can reveal files or copy relative/absolute paths.

### Refresh and cached status

Refresh checks the local working copy; it neither updates remote changes nor commits.

Reopening may display a saved file list before checking the actual disk state. A cached/unverified notice means the list may be stale. Commit, stash creation, and workspace revert/delete are temporarily unavailable. Wait or refresh. If validation fails, address the error rather than trusting the old list.

Working-copy subdirectories are supported; validation also checks their parent SVN administration metadata. The 0.6.3 native cache-format upgrade requires rebuilding old caches once and may cause an initial full scan.

Loading cost depends on file count, disk, antivirus, and filesystem state. Repository history length and local status checking are separate factors.

## Understand file status

| Status | Meaning | Next step |
| --- | --- | --- |
| Modified | Local edits to a versioned file | Review, then commit, stash, or revert. |
| Added | Scheduled addition, not yet committed | Confirm it belongs in the repository and commit. |
| Deleted | Scheduled deletion, not yet committed | Check the scope, then commit or revert. |
| Replaced | An original entry has been replaced | Review the complete operation. |
| Unversioned | Present locally but not versioned | Add before committing, or keep local. |
| Conflicted | Automatic reconciliation failed | Double-click the conflict or use Resolve Conflicts to open its comparison. |
| Missing | A versioned item is absent from disk | Restore it or schedule versioned deletion. |
| Obstructed | A filesystem item blocks SVN | Read the error and inspect path, item type, and working-copy state. |

Changes groups modified, added, deleted, and replaced entries. Unversioned is separate. The workspace is not an all-files browser; unchanged files may be absent.

### Revert versioned files

Select Revert on the file row, read the warning and full path, then confirm. This discards local changes, not committed history. Save a supported stash or independent backup first if needed.

### Delete unversioned files

Delete permanently removes the local target and directory contents without using the recycle bin. It is different from committing a versioned deletion. Check the path. Cancel or Close exits; clicking the overlay does not dismiss the confirmation.

## Commit changes

Commit sends selected local changes to the repository and creates a revision. Ordinary unselected edits remain local.

Write the message at the top; Recent Commit Messages loads messages in batches without fetching file lists. Closing the menu stops the search. The tree lists files, states, and relative locations. Hover over short status marks for their meaning. The bottom action area stays fixed while the file list scrolls.

The header checkbox selects or clears the entire current scope, including items hidden by search or filters. Selected/Total shows the count, and a bottom notice identifies hidden selections. Scrolling and collapsing nodes do not deselect them.

With a file row focused, Up/Down moves, Home/End jumps, Left/Right collapses, expands, or returns to the parent, and Space toggles selection.

Commit rows offer Revert (with an impact preview and confirmation), Timeline for file revision history, and Diff. Unsupported actions are hidden. Double-click a file row to open its diff.

### Choose the scope

1. Check the working-copy path and file tree.
2. Select files and directories deliberately. Use Include Descendants for a complete directory scope; expanding nodes or selecting Diff does not change selection.
3. Search/filter as needed, while checking the selected count.
4. Review diffs, then recheck selections and the message.
5. Commit. The page stays open with command output and refreshed file status.

Hidden selected files remain included. Use the actual selected count and scope rather than only the visible list.

### New files and directories

Add unversioned items first. Use Add to Version Control and Preview for directories, inspect their contents, then commit. Adding schedules the change; it does not upload it. Cancelling a commit may leave Added status.

### Directory limitations

Deleted/replaced directories require all related descendants. Copied directories do not support partial commits, and moved directories require the source, destination, and related changes. Follow the scope warning or use another SVN client for the complete operation.

### Commit messages

Explain what changed and why:

```text
Correct the default connection timeout

Use the team-agreed value to avoid timing out the first connection too early.
```

Adapt reused messages. After failure, retain the error and refresh to check the actual result rather than assuming complete success or no changes.

On macOS, closing the main window keeps the workspace state in the running application. Select the Dock icon to reopen it, or use Quit to exit.

## Get remote updates

An update can continue after you change pages. Completion refreshes the shared local revision and status. Leaving Update pauses automatic remote polling; returning resumes it.

The page shows local/remote revisions and tabs for incoming revisions and the latest update result. Select an incoming revision to review its files. File lists support status and path filters, directory grouping, and path copying.

For large SVN backlogs, the page shows the remote revision and the first matching commits while counting continues. A count such as `100+` is a lower bound. You can update immediately or cancel the check without changing the working copy. Select a revision to load its file list from memory. Both tabs show up to 100 files per page. Search and status filters cover the full file list. Automatic checks reuse matching history. Check again forces a fresh read.

1. Select Check and review remote commits and local changes.
2. Back up or stash supported unfinished work when needed.
3. Select Update and wait.
4. Review actual changed files, completion time, and conflicts in This update. Double-click a file to compare its before/after repository revisions; expand execution details for command output.
5. Check the workspace for conflicts and remaining local edits. The result remains until another update or workspace switch and does not represent uncommitted local work.

Incoming commits are selected from actual remote file and property changes using each node’s BASE revision. Commits already present locally are excluded even when the working-copy root has an older revision. A failed check leaves update availability unknown; retry before concluding that no updates are available. Remote checks reuse the saved security settings for the matching server.

The Update toolbar badge shares incoming-check results with this page. If a check fails, its last known count may remain visible with a failure hint; it does not prove that no updates exist. Use F5 or macOS Command-R to refresh local state without reloading the application.

The final count includes all incoming revisions, even when the list shows only the newest entries. Update may merge local edits or produce conflicts; it does not commit local work.

## Compare changes

Select a file for inline preview or use the diff page to choose a file inside the workspace.

| Mode | Comparison |
| --- | --- |
| Working copy vs base | Local content against the SVN working-copy base. |
| Between revisions | The same target at two explicitly supplied revisions. |
| Commit rN | The changes in a commit opened from its history details. |

Added lines have `+`; removed lines have `-`. Context helps locate the edit. Search is case-sensitive with previous/next navigation; Copy copies the full diff. Distinguish no differences from a load failure.

When reviewing several files from Commit, use Previous/Next and Return to Commit. Binary content may not provide a line-by-line text diff.

### Resolve conflicts

Conflicted files appear first in the workspace, including property-only conflicts. The Workspace toolbar icon shows a yellow count badge. Selecting a conflict displays a read-only comparison; double-click the file, select its Resolve Conflicts icon, or choose Open Comparison for the full editor.

- **Text:** Compare incoming, local, and available base content. Use Previous/Next Conflict, choose local or incoming blocks, or edit the result. Review the result before selecting Apply and Mark Resolved.
- **Properties:** Compare each conflicting property, choose or edit its final value, or remove it. File content and unrelated properties remain unchanged.
- **Trees:** Inspect both operations. For a file edited locally and deleted by the incoming change, keep the file or confirm deletion. For other cases, organize files with an appropriate SVN tool before marking the conflict resolved.

If content cannot be read safely, review the original conflict information and resolve it externally. If the conflict changes after it was loaded, reload and review again before applying. Check the resulting changes and commit separately.

### Choose a comparison tool

In **Settings → Default diff tool**, choose StoneSVN, VS Code, or a custom application. For a custom application, browse to the executable and include both `{left}` and `{right}` in its arguments. For example, use `--diff {left} {right}` with the VS Code CLI. **Test tool** opens two sample files.

Opening a text comparison launches the selected external tool. With the built-in default, use **VS Code** on the comparison page for a single comparison. The external comparison button is also available beside a Workspace text preview and in each eligible Commit file row. For SVN images and binary files, use the external comparison button to send both versions as raw bytes to a tool that supports the file type. StoneSVN supplies two temporary copies. Edits to those copies stay separate from the working copy. StoneSVN removes comparisons older than 24 hours at startup. Resolve conflicts in the built-in editor.

Use the file list button to show or hide the list. Drag its edge to resize it. The list starts collapsed for a single file or a narrow view. **Focus mode** hides navigation and the file list. Press Esc to restore the layout, then Esc again to return.

### Adjust diff text size

Use the − / + buttons beside diff search to adjust text from 10 to 28 pixels. The size is shared by workspace previews and the comparison page, saved automatically, and retained after restarting.

## Browse commit history

Timeline loads 20 commits at a time. It automatically fetches more when you scroll near the bottom or the list does not fill the window. You can also select Load more to retry a failed request. Combine author, keyword and date filters and select Query. Select Reset to clear them.

Select Cancel to stop a running query. A new search or leaving Timeline stops the previous query. The revision dialog shows up to 100 changed paths per page. Paging does not limit the files available to compare or export.

Check a revision, then Shift-click another checkbox to select the intervening rows in the displayed order. The footer counts all selected revisions and those outside the current page. Use the header checkbox to clear the selection. In branch history, a previously merged revision can be compared. **Merge selected** requires every selected revision to be eligible.

Choose **Compare selected** with two revisions checked. Changing the range and applying it refreshes the list of changed paths. The list includes empty directories and property changes. Switching files keeps the applied range. Choose the working copy mode to review local changes against the base.

Records show revision, author, date, and message. Hover over truncated fields for full text. Open a record for its full message and changed paths, then choose a file for the commit diff.

To export a revision, choose **Export this revision's changes** in the details and select a new destination folder. The export keeps repository-relative folders and reads file contents from that revision, not from local edits. Added and replaced nodes are exported in full; modified files and property-only directories keep the revision's state. Deleted paths, unchanged descendants, externals, and `.svn` metadata are skipped. Existing folders are not overwritten, the working copy is not modified, and an export inside the working copy is rejected.

If no records match, check filters or reset. Uncommitted edits appear in the workspace rather than the timeline.

## Stash unfinished changes

Stashes interrupt and resume a task. They are stored locally by working-copy path, not committed or shared with teammates.

### Create

1. Open Stash and select Create Stash.
2. Review text diffs and select files or hunks.
3. Select unversioned files/directories as whole files.
4. Enter a recognizable name.
5. Select Save and Remove from Working Copy.

Selected changes are removed after saving; unselected edits remain. Restored unversioned files stay unversioned. Conflicted versioned content, property-only changes, and non-text versioned changes are not supported by this flow; follow the actual preview.

### Restore and manage

| Action | Result |
| --- | --- |
| Apply | Restore to the original workspace, retaining the record. |
| Pop and Delete | Delete the record after successful application. |
| Delete | Delete only the record, leaving the working copy unchanged. |
| Copy/export patch | Export only the text-patch portion. |

Patch exports omit separately stored unversioned file content. A stash containing only unversioned files may have no exportable text patch. Back up those files separately when moving or preserving them.

If saving succeeds but removing local edits fails, the record is retained: refresh and inspect remaining changes. After application failure, inspect before retrying. Clearing application data may erase stashes; commit important work or keep independent backups.

## File and folder history

Open Timeline from the toolbar for project history. In Properties, right-click a file or folder and choose Timeline to limit history to that path. You can also enter a path in Timeline and press Enter. Click a revision or message, or double-click a row, to open commit details. Check two revisions and choose **Compare selected** to see their differences. In file history, choose **Diff** for a single change. Choose Entire project to clear the path. Choose **Line blame** for a UTF-8 text file to see the author and revision of each line. Workspace and file history use BASE, excluding local edits. Open commit details for a specific revision. Hover over a line for the date and message or click its revision to see the diff.

## Settings and display

| Setting | Meaning |
| --- | --- |
| Language | Simplified/Traditional Chinese, English, Japanese, Korean. The toolbar also offers a language shortcut at window widths of 1024 pixels and above. |
| Theme | Light, Dark, or System. |
| SVN executable | Empty for bundled SVN with system fallback, or a custom executable path. |
| Remembered servers | Inspect/remove saved TLS or certificate exceptions. |
| Default encoding | UTF-8, GBK, or GB2312 for decoding; does not rewrite file encodings. |
| File filtering | Global rules, one per line, disabled by default; initial rule is `.gitignore`. |

Filtering reads Settings rules, not `.gitignore` content. The initial rule hides that file itself. Enabled matches are omitted from changes and commit candidates; disable to reveal them. Rules are local across workspaces and do not alter SVN ignore properties, versioning, or updates.

- A name without `/` matches at any depth, for example `.gitignore`, `*.log`, or `temp?.txt`.
- Paths containing `/` match from the workspace root; the leading slash is optional. `/_tmp1010/log*` equals `_tmp1010/log*`, but does not match `other/_tmp1010/log`.
- `*` stays within a directory, `?` matches one non-separator, and `**` spans directories. `/_tmp1010/**/log` includes zero or more intermediate directories.
- A matched directory includes descendants. `/_tmp1010/log/*` filters direct children and their descendants but retains `log`; `/_tmp1010/log` filters the directory too. Complete path segments prevent `log` from matching `logger`.
- Any matching rule filters the item. `!` negation is unsupported; `!`, `#`, and brackets are literal characters. Blank lines and surrounding whitespace are ignored. `..` cannot escape the workspace.

Add and Commit recheck rules. A recursive add containing filtered items is blocked before adding and identifies the path. Directory deletion, replacement, copy, or move is blocked when its required scope cannot be safely split. Other SVN clients do not read these rules.

HTTP(S) authentication failures open a username/password dialog. When the repository URL contains a username, that account is prefilled and fixed. Entered credentials stay in memory for the current session only; restart requires signing in again. Passwords are passed to SVN through standard input and are not saved in settings or the SVN credential cache. Existing server-specific TLS and certificate exceptions still apply. Cancelling stops the operation; if credentials are rejected, correct them on the next manual attempt. Background update checks do not open authentication dialogs.

There is no need to preconfigure server compatibility. A TLS handshake failure can prompt for legacy TLS compatibility for the displayed host and port. Certificate validation failure prompts separately for trusting an invalid certificate. Confirmation retries the connection; cancelling retains the error. Authentication failure does not trigger either prompt.

Legacy TLS and expired, self-signed, or mismatched certificate exceptions reduce connection security. Confirm only for trusted servers. Decisions are saved per host/port and restored after restart; remove them from Remembered Servers to revalidate. Previous manual settings migrate automatically.

TLS compatibility uses [OpenSSL process configuration](https://docs.openssl.org/3.5/man5/config/) and requires an OpenSSL-based SVN. Trusting a certificate alone does not lower the TLS security level. Configuration is passed only to matching SVN processes, does not rewrite system configuration, and does not replace authentication. Commit, Checkout, Switch, and Merge perform a read-only connection check first; mutation commands are not automatically repeated after TLS prompts. Replace an older compatibility launcher with the normal `svn` path if needed.

Reduced-motion system preferences reduce animation while preserving loading text. Workspace controls support Tab, arrow keys, Home/End, and Enter on the focused action. This guide does not promise additional global shortcuts.

## Troubleshooting

| Problem | Action |
| --- | --- |
| SVN not found | Clear the custom path to retry automatic detection, or browse to the SVN executable. |
| Not a working copy | Choose the `.svn` working-copy root or check out first. |
| Commit/Stash/Revert unavailable | Check cached validation, in-progress operations, and applicable selection. |
| New file absent from Changes | Look in Unversioned and add it before committing. |
| Missing list entries | Check status filters and file filtering, then refresh; unchanged files may be omitted. |
| Update conflict | Review content, resolve conflicts, mark resolved, and refresh. |
| Working copy locked | If no SVN command is active, use Cleanup; follow persistent SVN errors. |
| Authentication/certificate/network error | Check URL, access, network, and team certificates; retain the original error. |
| Stash not visible | Return to the creation path; records do not automatically follow moved workspaces. |
| Garbled text | Check file/default encoding; do not revert to fix display decoding. |
| Recover after delete/revert | Uncommitted work may not be recoverable through SVN; check backups/editor history. |

Reports should include version, OS, steps, expected/actual results, and the full error, with screenshots if useful. Remove credentials and sensitive URLs/content before sharing. Report through [Issues](https://github.com/firzen/StoneSVN/issues).

## Feature boundaries

Properties supports versioned rename/move, scheduled deletion, and recursive revert. Move targets are complete workspace-relative paths whose parents are already versioned. Review and commit renames/moves separately. Revert Local Changes discards descendant content, properties, and scheduled changes; uncommitted work may be permanently lost.

Resolve Conflicts opens the dedicated comparison from the workspace or Properties. Text and property conflicts are reviewed separately; supported file edit/delete tree conflicts offer keep/delete choices. Other tree conflicts and unreadable conflict values require manual handling. Applying a resolution does not commit it.

When the same repository moves, right-click the SVN working copy in the left project list and select **Relocate repository…** below **Copy URL**. You can do this without switching projects. Check the local path and current URL, then enter the full new URL for that working copy and select **Relocate**. SVN validates repository identity. It neither switches branches nor relocates external working copies automatically.

Right-click an SVN project and choose **Branches and tags**. Browse the repository or enter a repository-relative path such as `^/team/branches`. Creating a branch or tag commits a server-side copy immediately after confirmation. It uses HEAD or the revision you enter and excludes local edits. You can switch after creating a branch. Finish or stash tracked changes before switching. If the copy succeeds but switching fails, switch to the existing branch after resolving the issue. For the active project, select a source in **Switch branch** to preview a merge in Timeline.

SVN base content, local edits, and repository history are different layers: Refresh checks local state, Update retrieves remote content, Commit sends local changes, Revert discards local edits, and Stash saves work locally. Confirm the intended layer before acting.

For an abbreviated walkthrough, see [Quick start](../QUICKSTART.md).
