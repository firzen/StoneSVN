import AppKit
import FinderSync
import os.log

private struct WorkspaceStatus: Decodable {
    let scanned_at: TimeInterval
    let paths: [String: String]
}

private struct Snapshot: Decodable {
    let roots: [String: String]
}

@objc(StoneSVNFinderSync)
final class StoneSVNFinderSync: FIFinderSync {
    private let controller = FIFinderSyncController.default()
    private var snapshot = Snapshot(roots: [:])
    private var cacheStamp: Date?
    private var statuses: [String: (stamp: Date, status: WorkspaceStatus)] = [:]
    private var watchedFolders: Set<URL> = []
    private var requestedURLs: Set<URL> = []
    private var appliedBadges: [URL: String] = [:]
    private var timer: Timer?

    private let cacheURL: URL? = {
        // NSHomeDirectory reports the extension's sandbox container.
        guard let home = getpwuid(getuid())?.pointee.pw_dir else { return nil }
        return URL(fileURLWithPath: String(cString: home), isDirectory: true)
            .appendingPathComponent("Library/Application Support/com.orcasvn.desktop/Finder/workspaces.json")
    }()

    override init() {
        super.init()
        let badges: [(String, String, NSColor)] = [
            ("normal", "✓", .systemGreen),
            ("unversioned", "?", .systemGray),
            ("added", "+", .systemGreen),
            ("modified", "•", .systemBlue),
            ("deleted", "−", .systemRed),
            ("missing", "!", .systemOrange),
            ("conflicted", "!", .systemRed),
        ]
        for (name, glyph, color) in badges {
            let image = NSImage(size: NSSize(width: 24, height: 24), flipped: false) { _ in
                color.setFill()
                NSBezierPath(ovalIn: NSRect(x: 1, y: 1, width: 22, height: 22)).fill()
                let text = NSAttributedString(string: glyph, attributes: [
                    .font: NSFont.boldSystemFont(ofSize: 15),
                    .foregroundColor: NSColor.white,
                ])
                let size = text.size()
                text.draw(at: NSPoint(x: (24 - size.width) / 2, y: (24 - size.height) / 2))
                return true
            }
            controller.setBadgeImage(image, label: localized(name), forBadgeIdentifier: name)
        }
        refresh()
        timer = Timer.scheduledTimer(withTimeInterval: 3, repeats: true) { [weak self] _ in
            self?.refresh()
        }
    }

    deinit { timer?.invalidate() }

    override func beginObservingDirectory(at url: URL) {
        watchedFolders.insert(url)
    }

    override func endObservingDirectory(at url: URL) {
        watchedFolders.remove(url)
        requestedURLs = requestedURLs.filter { candidate in
            watchedFolders.contains { contains($0.path, candidate.path) }
        }
        appliedBadges = appliedBadges.filter { requestedURLs.contains($0.key) }
    }

    override func requestBadgeIdentifier(for url: URL) {
        requestedURLs.insert(url)
        appliedBadges.removeValue(forKey: url)
        setBadge(for: url)
    }

    override func menu(for menuKind: FIMenuKind) -> NSMenu? {
        guard menuKind == .contextualMenuForItems || menuKind == .contextualMenuForContainer else { return nil }
        guard selectedWorkspace() != nil else { return nil }
        let menu = NSMenu()
        let actions: [(String, Selector, String, String)] = [
            ("Open in StoneSVN", #selector(openWorkspace(_:)), "folder", "↗"),
            ("SVN Update…", #selector(openUpdate(_:)), "arrow.down", "↓"),
            ("SVN Commit…", #selector(openCommit(_:)), "arrow.up", "↑"),
            ("SVN Timeline", #selector(openTimeline(_:)), "clock.arrow.circlepath", "◷"),
        ]
        for (title, action, symbol, fallback) in actions {
            let item = NSMenuItem(title: localized(title), action: action, keyEquivalent: "")
            if action == #selector(openTimeline(_:)), (controller.selectedItemURLs()?.count ?? 0) > 1 { continue }
            item.target = self
            item.image = menuIcon(symbol: symbol, fallback: fallback)
            menu.addItem(item)
        }
        return menu
    }

    private func selectedWorkspace() -> String? {
        let urls = controller.selectedItemURLs() ?? []
        let target = urls.first ?? controller.targetedURL()
        guard let target = target, let root = root(for: target.path),
              urls.allSatisfy({ self.root(for: $0.path) == root }) else { return nil }
        return root
    }

    private func menuIcon(symbol: String, fallback: String) -> NSImage {
        if #available(macOS 12.0, *),
           let image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 14, weight: .medium)
                .applying(.init(paletteColors: [.systemGreen]))) {
            image.isTemplate = false
            return image
        }
        return NSImage(size: NSSize(width: 16, height: 16), flipped: false) { _ in
            let text = NSAttributedString(string: fallback, attributes: [
                .font: NSFont.boldSystemFont(ofSize: 14),
                .foregroundColor: NSColor.systemGreen,
            ])
            let size = text.size()
            text.draw(at: NSPoint(x: (16 - size.width) / 2, y: (16 - size.height) / 2))
            return true
        }
    }

    // Finder dispatches the selector with a reconstructed menu item.
    @objc private func openWorkspace(_ sender: Any?) { openView("workspace") }
    @objc private func openUpdate(_ sender: Any?) { openView("update") }
    @objc private func openCommit(_ sender: Any?) { openView("commit") }
    @objc private func openTimeline(_ sender: Any?) { openView("log") }

    private func openView(_ action: String) {
        guard let root = selectedWorkspace(), let url = handoffURL(action: action, root: root) else {
            os_log("Finder action has no registered working copy", type: .error)
            return
        }
        if #available(macOS 10.15, *) {
            // Always route to the app that contains this extension.
            let application = Bundle(for: Self.self).bundleURL
                .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            NSWorkspace.shared.open([url], withApplicationAt: application, configuration: .init()) { _, error in
                if let error = error {
                    os_log("Finder action failed to open StoneSVN: %{public}d", type: .error, (error as NSError).code)
                }
            }
        } else if !NSWorkspace.shared.open(url) {
            os_log("Finder action failed to open StoneSVN", type: .error)
        }
    }

    private func handoffURL(action: String, root: String) -> URL? {
        var components = URLComponents()
        components.scheme = "stonesvn-finder"
        components.host = "workspace"
        components.path = "/" + action
        var items = [URLQueryItem(name: "path", value: root)]
        if action != "workspace" {
            let urls = controller.selectedItemURLs() ?? []
            let targets = urls.isEmpty ? [controller.targetedURL()].compactMap { $0 } : urls
            if targets.count > 1 && targets.contains(where: { $0.path == root }) { return nil }
            let prefix = root.hasSuffix("/") ? root : root + "/"
            for target in targets where target.path != root {
                guard target.path.hasPrefix(prefix) else { return nil }
                items.append(URLQueryItem(name: "target", value: String(target.path.dropFirst(prefix.count))))
            }
        }
        components.queryItems = items
        // Rust decodes application/x-www-form-urlencoded query values.
        components.percentEncodedQuery = components.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
        return components.url
    }

    private func refresh() {
        guard let url = cacheURL else { return }
        let stamp = try? url.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate
        if stamp != cacheStamp {
            if let stamp = stamp, let data = try? Data(contentsOf: url),
               let updated = try? JSONDecoder().decode(Snapshot.self, from: data) {
                snapshot = updated
                cacheStamp = stamp
            } else if stamp == nil {
                snapshot = Snapshot(roots: [:])
                cacheStamp = nil
            }
            let directories = Set(snapshot.roots.keys.map { URL(fileURLWithPath: $0, isDirectory: true) })
            if controller.directoryURLs != directories { controller.directoryURLs = directories }
        }
        let visibleRoots = Set(requestedURLs.compactMap { root(for: $0.path) })
        statuses = statuses.filter { visibleRoots.contains($0.key) }
        let directory = url.deletingLastPathComponent().appendingPathComponent("statuses")
        for root in visibleRoots {
            guard let key = snapshot.roots[root], !key.contains("/"), key.hasSuffix(".json") else { continue }
            let file = directory.appendingPathComponent(key)
            guard let stamp = try? file.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate else {
                statuses.removeValue(forKey: root)
                continue
            }
            if stamp != statuses[root]?.stamp,
               let data = try? Data(contentsOf: file),
               let status = try? JSONDecoder().decode(WorkspaceStatus.self, from: data) {
                statuses[root] = (stamp, status)
            }
        }
        for url in requestedURLs { setBadge(for: url) }
    }

    private func setBadge(for url: URL) {
        let path = url.path
        var badge = ""
        if let root = root(for: path), let status = statuses[root]?.status,
           Date().timeIntervalSince1970 - status.scanned_at < 180 {
            let prefixLength = root.hasSuffix("/") ? root.count : root.count + 1
            let relative = root == path ? "." : String(path.dropFirst(prefixLength))
            badge = status.paths[relative] ?? (relative == "." ? "normal" : "")
        }
        if appliedBadges[url] != badge {
            appliedBadges[url] = badge
            controller.setBadgeIdentifier(badge, for: url)
        }
    }

    private func root(for path: String) -> String? {
        snapshot.roots.keys.filter { contains($0, path) }.max { $0.count < $1.count }
    }

    private func contains(_ root: String, _ path: String) -> Bool {
        path == root || path.hasPrefix(root.hasSuffix("/") ? root : root + "/")
    }

    private func localized(_ key: String) -> String {
        Bundle(for: Self.self).localizedString(forKey: key, value: key, table: nil)
    }
}
