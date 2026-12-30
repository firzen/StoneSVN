# Windows Explorer integration

English | [简体中文](windows-integration.zh-CN.md)

Windows installers install StoneSVN for all users in a protected program directory. Installation requires administrator permission. Both NSIS and MSI register the Explorer COM classes under `HKLM\Software\Classes\CLSID`, with matching machine-scoped menu registrations. The uninstaller removes those registrations only when their DLL path belongs to that installation.

An elevated Explorer session can ignore per-user COM registration. The static StoneSVN menu can then appear disabled while its commands are missing. Restarting Windows does not correct the registration scope. On an affected Windows PC, registering the original published extension in the machine scope restored folder, directory-background and file menus, including scoped timeline and file-diff actions. No change to the command-state implementation was required.

For an older per-user installation with this symptom, use the system-wide installer when it is available. Preserve settings and working copies. Do not copy machine registrations that reference a DLL in a user-writable directory. If Explorer retains an older loaded extension after an upgrade, finish file transfers before restarting Windows Explorer in Task Manager. A computer reboot is not a prerequisite for menu activation.

Validation must include a real Windows Explorer session: open a folder menu, a directory-background menu and a file menu; invoke timeline and diff actions and check their target paths. Compiling the DLL or constructing its class factory directly does not verify Explorer's registration lookup.

## Status overlays

Add SVN working copies to StoneSVN to show their Explorer overlays.
StoneSVN refreshes their snapshots at startup and during periodic status checks. Explorer reads
the last snapshot, so changes made while StoneSVN is closed may be stale.
A changed descendant marks its ancestors up to the working copy root.
Conflict takes precedence over modified, which takes precedence over normal.
Windows shares overlay slots with other applications. Restart the Explorer
session after installing the overlay handlers to load their registrations.
