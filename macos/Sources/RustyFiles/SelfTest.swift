import AppKit
import IOKit.pwr_mgt
import os

/// Development aid (RF_SELFTEST): the file operation engine and its undo, run for real in a
/// scratch folder, each step checked; prints PASS or FAIL lines and quits.
@MainActor
enum SelfTest {
    private static var failures = 0

    private static func check(_ ok: Bool, _ what: String) {
        print((ok ? "PASS " : "FAIL ") + what)
        if !ok { failures += 1 }
    }

    private static func finish(_ root: URL) {
        try? FileManager.default.removeItem(at: root)
        print(failures == 0 ? "ALL PASSED" : "\(failures) FAILED")
        exit(failures == 0 ? 0 : 1)
    }

    static func run() {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("rf-selftest-\(UUID().uuidString)")
        let a = root.appendingPathComponent("a"), b = root.appendingPathComponent("b")
        try? fm.createDirectory(at: a.appendingPathComponent("folder/inner"), withIntermediateDirectories: true)
        try? fm.createDirectory(at: b, withIntermediateDirectories: true)
        try? Data(repeating: 7, count: 3_000_000).write(to: a.appendingPathComponent("big.bin"))
        try? "hello".write(to: a.appendingPathComponent("folder/inner/note.txt"), atomically: true, encoding: .utf8)
        let um = FileUndo.shared.manager

        do {
            let pin = SidebarView.Item(kind: .pinned, title: "Pin", icon: "folder", url: root)
            let row = SidebarView.Item(kind: .tree, title: "Tree", icon: "folder", url: root)
            check(SidebarListView.pinnedTreeIndex([pin, row], target: root, followTree: true) == 1, "prefer tree over pin")
            check(SidebarListView.pinnedTreeIndex([pin, row], target: root, followTree: false) == nil, "keep pin when follow is off")
            check(SidebarListView.pinnedTreeIndex([pin], target: root, followTree: true) == nil, "pin fallback")
        }

        let sidebarOrder = AppSettings.defaultSidebarSectionOrder
        check(AppSettings.normalizedSidebarSectionOrder([]) == sidebarOrder,
              "a missing sidebar order keeps the original layout")
        check(AppSettings.normalizedSidebarSectionOrder(["drives", "unknown", "drives"]) == [.drives, .libraries, .pinned, .cloud, .tree, .tags],
              "the saved sidebar order skips duplicates and unknown sections and appends missing ones")
        check(SidebarSectionOrderView.moving(sidebarOrder, from: 0, before: sidebarOrder.count) == Array(sidebarOrder.dropFirst()) + [.libraries]
                && SidebarSectionOrderView.moving(sidebarOrder, from: 1, before: 0).first == .pinned
                && SidebarSectionOrderView.moving(sidebarOrder, from: 1, before: 2) == sidebarOrder,
              "a sidebar drop can move a section to either end or leave it in place")

        check(FileListController.isDatalessFlags(0x4000_0000) && FileListController.isDatalessFlags(0x4000_0001)
                && !FileListController.isDatalessFlags(0) && !FileListController.isDatalessFlags(0x8000_0001),
              "only the SF_DATALESS flag marks an item as online-only")
        check(!FileListController.isOnlineOnly(a.appendingPathComponent("big.bin").path),
              "a local file is not treated as online-only")
        check(!PreviewPane.hoverDetails(a.appendingPathComponent("big.bin"), folder: false).isEmpty,
              "hover details still read metadata for local files")
        do {
            // a user's own tag list without Finder's red: a file tagged red still gets a red dot (issue 7148)
            let finderRed = NSWorkspace.shared.fileLabels.count > 6 ? NSWorkspace.shared.fileLabels[6] : ""
            let savedTags = UserDefaults.standard.object(forKey: "tagList")
            TagStore.all = [TagStore.Tag(name: "selftest-only", color: 2)]
            check(!finderRed.isEmpty && TagStore.color(of: finderRed) == TagStore.color(6) && TagStore.color(of: "no such tag") == nil,
                  "a Finder colour tag has its colour even when the user's tag list leaves it out (issue 7148)")
            UserDefaults.standard.set(savedTags, forKey: "tagList")
        }

        do {
            let fakeLib = root.appendingPathComponent("Library")
            let cloud = fakeLib.appendingPathComponent("CloudStorage")
            try fm.createDirectory(at: cloud.appendingPathComponent("GoogleDrive-work"), withIntermediateDirectories: true)
            try Data().write(to: cloud.appendingPathComponent("stray-deck.pptx"))
            let places = SidebarView.cloudPlaces(in: fakeLib)
            check(places.count == 1 && places[0].title == "Google Drive",
                  "cloudPlaces lists only folders in CloudStorage and skips stray files")
        } catch {
            check(false, "cloudPlaces fixture failed: \(error)")
        }

        do {
            // ⌘W is Close Tab, sent to the window in use: Properties has to answer it
            PropertiesWindow.show([a])
            let w = NSApp.windows.first { $0.windowController is PropertiesWindow && $0.isVisible }
            check(w?.tryToPerform(#selector(BrowserWindowController.closeTab(_:)), with: nil) == true && w?.isVisible == false, "⌘W closes Properties")
        }

        do {
            let folder = try Folder.open(path: a.path, column: .name, ascending: true, foldersFirst: true, showHidden: false)
            let tab = BrowserTab(url: a)
            tab.folder = folder
            tab.error = ("old error", false)
            let list = FileListController()
            list.show(folder, at: tab.url, selecting: ["big.bin"])
            tab.url = b
            check(tab.folder == nil && tab.error == nil, "changing a tab's URL discards the previous listing and error")
            list.holdWhileLoading()
            check(list.numberOfRows(in: list.table) > 0 && list.card.blocksFileInteraction,
                  "the grace period keeps drawing the previous rows without mouse interaction")
            check(list.url == nil && list.folder == nil && list.selectedURLs.isEmpty && list.contextMenu().items.isEmpty,
                  "the previous directory is not actionable during the grace period")
            let next = try Folder.open(path: b.path, column: .name, ascending: true, foldersFirst: true, showHidden: false)
            list.show(next, at: b, selecting: [])
            check(list.url == b && !list.card.blocksFileInteraction,
                  "a quick result replaces the held rows and restores interaction")
            list.show(folder, at: a, selecting: ["big.bin"])
            list.holdWhileLoading()
            list.showLoading()
            check(list.numberOfRows(in: list.table) == 0 && list.selectedURLs.isEmpty,
                  "the loading state clears the held rows")
        } catch {
            check(false, "directory loading regression fixture opens: \(error)")
        }

        do {
            let gestureList = FileListController()
            var tabs: [URL] = []
            gestureList.onOpenInNewTab = { tabs.append($0) }
            let listing = try Folder.open(path: a.path, column: .name, ascending: true, foldersFirst: true, showHidden: false)
            gestureList.show(listing, at: a, selecting: [])
            let folderRow = listing.rowOf(name: "folder").map(Int.init) ?? -1
            let fileRow = listing.rowOf(name: "big.bin").map(Int.init) ?? -1
            check(gestureList.middleClicked(row: folderRow) && tabs.first?.path == a.appendingPathComponent("folder").path,
                  "Ctrl+double-click takes the middle-click path: a folder opens in a new tab (issue 3256)")
            check(!gestureList.middleClicked(row: fileRow) && tabs.count == 1,
                  "Ctrl+double-click on a file opens no tab (issue 3256)")
            check(!gestureList.middleClicked(row: -1) && tabs.count == 1,
                  "Ctrl+double-click on empty space opens no tab (issue 3256)")
        } catch {
            check(false, "the Ctrl+double-click gesture fixture opens: \(error)")
        }

        let permissionList = FileListController()
        let permissionHost = NSView(frame: NSRect(x: 0, y: 0, width: 800, height: 500))
        permissionList.card.frame = permissionHost.bounds
        permissionHost.addSubview(permissionList.card)
        permissionList.show(error: "Test permission error", at: a, needsAccess: true)
        permissionList.card.needsLayout = true
        permissionList.card.layoutSubtreeIfNeeded()
        let privacyButton = permissionList.card.subviews.compactMap { $0 as? ClosureButton }
            .first { $0.title == String(localized: "Open Privacy Settings") }
        let buttonHit = privacyButton.map { button in
            let center = NSPoint(x: button.frame.midX, y: button.frame.midY)
            return permissionList.card.hitTest(permissionHost.convert(center, from: permissionList.card)) === button
        }
        check(buttonHit == true, "the privacy settings button receives hits above the file view")

        let shut = root.appendingPathComponent("shut")
        try? fm.createDirectory(at: shut, withIntermediateDirectories: true)
        try? fm.setAttributes([.posixPermissions: 0], ofItemAtPath: shut.path)
        check(!BrowserWindowController.describe(FsError.PermissionDenied(path: shut.path), at: shut).needsAccess
                && BrowserWindowController.describe(FsError.PrivacyDenied(path: shut.path), at: shut).needsAccess,
              "Full Disk Access is offered for a folder macOS keeps private, not for one its permissions keep shut")
        check(BrowserWindowController.isOutOfReach(shut.appendingPathComponent("inner"))
                && !BrowserWindowController.isOutOfReach(root.appendingPathComponent("nope")),
              "a typed path in a folder that can't be searched is told from one that is not there")
        try? fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: shut.path)

        check(AppSettings.normalizedPackageExtension(" .APP ") == "app" && AppSettings.normalizedPackageExtension("xcodeproj") == "xcodeproj",
              "package extension entries normalize case and accept an optional leading dot")
        check([" ", ".", "..app", "bad/path", "app, bundle"].allSatisfy { AppSettings.normalizedPackageExtension($0) == nil },
              "package extension entries reject empty input, paths and multiple extensions")
        check(Set(["app", "framework", "xcodeproj"]).isSubset(of: Set(AppSettings.defaultPackageExtensions)),
              "default package extensions cover apps, frameworks and Xcode projects")
        check(ItemDisplay.isPackageDirectory(named: "Demo.app", extraExtensions: []),
              "system package types are recognized with an empty extra list")
        let custom = "Demo.RFSELFTESTBUNDLE"
        check(!ItemDisplay.isPackageDirectory(named: custom, extraExtensions: [])
                  && ItemDisplay.isPackageDirectory(named: custom, extraExtensions: ["rfselftestbundle"])
                  && !ItemDisplay.isPackageDirectory(named: custom, extraExtensions: []),
              "custom extensions supplement rather than alter the cached system result")

        let cliDir = root.appendingPathComponent("cli-bin", isDirectory: true)
        do {
            let installed = try TerminalCommand.install(into: cliDir, appBundlePath: "/Applications/rusty's files.app")
            let rf = cliDir.appendingPathComponent("rf")
            let rustyfiles = cliDir.appendingPathComponent("rustyfiles")
            let script = (try? String(contentsOf: rf, encoding: .utf8)) ?? ""
            check(installed == cliDir
                      && fm.isExecutableFile(atPath: rf.path)
                      && fm.isExecutableFile(atPath: rustyfiles.path)
                      && TerminalCommand.installedDirectory(in: [cliDir]) == cliDir
                      && script.contains("APP='/Applications/rusty'\\''s files.app'"),
                  "terminal command install writes executable rf and rustyfiles launchers with escaped app path")
            try TerminalCommand.uninstall(from: [cliDir])
            check(!fm.fileExists(atPath: rf.path)
                      && !fm.fileExists(atPath: rustyfiles.path)
                      && TerminalCommand.installedDirectory(in: [cliDir]) == nil,
                  "terminal command uninstall removes both managed launchers")
            try "custom".write(to: rf, atomically: true, encoding: .utf8)
            var conflictRejected = false
            do {
                _ = try TerminalCommand.install(into: cliDir, appBundlePath: "/Applications/rustyfiles.app")
            } catch {
                conflictRejected = true
            }
            try TerminalCommand.uninstall(from: [cliDir])
            check(conflictRejected && ((try? String(contentsOf: rf, encoding: .utf8)) == "custom"),
                  "terminal command install and uninstall leave unrelated existing files untouched")
        } catch {
            check(false, "terminal command self-test failed: \(error)")
        }

        let display = ItemDisplay()
        let unread = FileItem(
            name: "a.txt", ext: "txt", isDir: false, size: 0, modifiedMs: 0, createdMs: 0, hidden: false, link: false, unread: true)
        check(display.size(unread).isEmpty && Grouping.title(unread, by: .size, display: display) == String(localized: "Unknown"),
              "a file whose size is unknown is not shown as an empty one")

        let tileItem = TileItem()
        tileItem.tile.hoverPoint = NSPoint(x: 10, y: 10)
        tileItem.tile.hovered = true
        tileItem.prepareForReuse()
        check(!tileItem.tile.hovered && tileItem.tile.hoverPoint == nil, "a reused grid tile forgets the old item's hover")

        // Extend alternating row stripes into empty space (issue 3600): off by default, continuous parity.
        do {
            let defaults = UserDefaults.standard
            let savedExtend = defaults.object(forKey: "extendAlternatingRows")
            defaults.removeObject(forKey: "extendAlternatingRows")
            check(AppSettings.extendAlternatingRows == false,
                  "extendAlternatingRows defaults to false (issue 3600)")
            if let savedExtend { defaults.set(savedExtend, forKey: "extendAlternatingRows") } else { defaults.removeObject(forKey: "extendAlternatingRows") }

            let rowH: CGFloat = 30
            let zeroRects = FileTableView.extraStripeRects(existingCount: 0, startY: 0, rowHeight: rowH, maxY: 150, x: 6, width: 200)
            check(zeroRects == [
                NSRect(x: 6, y: 30, width: 200, height: 30),
                NSRect(x: 6, y: 90, width: 200, height: 30),
            ], "extraStripeRects keeps odd-row parity for 0 items (issue 3600)")

            let oddRects = FileTableView.extraStripeRects(existingCount: 3, startY: 90, rowHeight: rowH, maxY: 210, x: 6, width: 200)
            check(oddRects == [
                NSRect(x: 6, y: 90, width: 200, height: 30),
                NSRect(x: 6, y: 150, width: 200, height: 30),
            ], "extraStripeRects starts immediately after an odd row count with zero gap (issue 3600)")

            let evenRects = FileTableView.extraStripeRects(existingCount: 4, startY: 120, rowHeight: rowH, maxY: 240, x: 6, width: 200)
            check(evenRects == [
                NSRect(x: 6, y: 150, width: 200, height: 30),
                NSRect(x: 6, y: 210, width: 200, height: 30),
            ], "extraStripeRects skips one row after an even row count with no duplicate stripe (issue 3600)")

            let emptyRange = FileTableView.extraStripeRects(existingCount: 3, startY: 120, rowHeight: rowH, maxY: 120, x: 6, width: 200)
            check(emptyRange.isEmpty, "extraStripeRects returns empty when there is no room below the last row (issue 3600)")

            let listRects = FileTableView.extraStripeRects(existingCount: 3, startY: 8 + 3 * 32, rowHeight: 28, step: 32, maxY: 200, x: 6, width: 240)
            check(listRects == [
                NSRect(x: 6, y: 104, width: 240, height: 28),
                NSRect(x: 6, y: 168, width: 240, height: 28),
            ], "extraStripeRects supports custom step/gap for List view alignment (issue 3600)")

            let sampleRow = FileRowView(frame: NSRect(x: 0, y: 0, width: 400, height: Metrics.rowHeight))
            sampleRow.geometry = ListGeometry(gutter: 24)
            let detailsBox = sampleRow.box
            let detailsStripes = FileTableView.extraStripeRects(existingCount: 1, startY: Metrics.rowHeight, rowHeight: Metrics.rowHeight, maxY: Metrics.rowHeight * 2, x: detailsBox.minX, width: detailsBox.width)
            check(detailsStripes == [NSRect(x: 6, y: Metrics.rowHeight, width: 400 - 6 - (6 + 24), height: Metrics.rowHeight)],
                  "extraStripeRects matches Details row box geometry and rowHeight (issue 3600)")

            sampleRow.inColumn = true
            sampleRow.frame = NSRect(x: 0, y: 0, width: 250, height: ColumnMetrics.rowH)
            let columnBox = sampleRow.box
            let columnStripes = FileTableView.extraStripeRects(existingCount: 1, startY: 4 + ColumnMetrics.rowH, rowHeight: ColumnMetrics.rowH, maxY: 4 + ColumnMetrics.rowH * 2, x: columnBox.minX, width: columnBox.width)
            check(columnStripes == [NSRect(x: 4, y: 4 + ColumnMetrics.rowH, width: 241, height: ColumnMetrics.rowH)],
                  "extraStripeRects matches Columns row box geometry and rowH (issue 3600)")
        }

        // Folder previews in Tiles (issue 3249): the collage the tile gate asks for, and the
        // signals the gate itself reads (a package, a custom icon) where they live.
        do {
            func pngData(_ color: NSColor) -> Data {
                let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: 32, pixelsHigh: 32, bitsPerSample: 8, samplesPerPixel: 4,
                                           hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
                NSGraphicsContext.saveGraphicsState()
                NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
                color.setFill()
                NSRect(x: 0, y: 0, width: 32, height: 32).fill()
                NSGraphicsContext.restoreGraphicsState()
                return rep.representation(using: .png, properties: [:])!
            }
            let pics = root.appendingPathComponent("folder-preview")
            try? fm.createDirectory(at: pics, withIntermediateDirectories: true)
            try? pngData(.blue).write(to: pics.appendingPathComponent("a.png"))
            try? pngData(.red).write(to: pics.appendingPathComponent("b.png"))
            try? "text".write(to: pics.appendingPathComponent("c.txt"), atomically: true, encoding: .utf8)
            let preview = ThumbnailCache.folderCollage(pics.path, side: 96, scale: 2)
            check(preview != nil && preview!.width == 192 && preview!.height == 192,
                  "a folder with pictures gets a preview collage (issue 3249)")
            let empty = root.appendingPathComponent("folder-preview-empty")
            try? fm.createDirectory(at: empty, withIntermediateDirectories: true)
            check(ThumbnailCache.folderCollage(empty.path, side: 96, scale: 2) == nil,
                  "an empty folder gets no preview and keeps the folder icon (issue 3249)")
            let plain = root.appendingPathComponent("folder-preview-plain")
            try? fm.createDirectory(at: plain, withIntermediateDirectories: true)
            try? "text".write(to: plain.appendingPathComponent("only.txt"), atomically: true, encoding: .utf8)
            check(ThumbnailCache.folderCollage(plain.path, side: 96, scale: 2) == nil,
                  "a folder with no picturable children gets no preview (issue 3249)")
            check(ThumbnailCache.folderCollage(pics.path, side: 96, scale: 2, onlineOnly: { _ in true }) == nil,
                  "an online-only folder never probes its dataless children for a collage (issue 7622)")
            check(ThumbnailCache.folderCollage(pics.path, side: 96, scale: 2, onlineOnly: { $0.hasSuffix("a.png") }) != nil,
                  "a folder collage skips online-only children and still uses local ones (issue 7622)")
            check(ThumbnailCache.childThumbnail(pics.appendingPathComponent("a.png").path, side: 96, scale: 2, onlineOnly: { _ in true }) == nil,
                  "childThumbnail never probes an online-only file (issue 7622)")
            check(ItemDisplay.isPackageDirectory(named: "Demo.app", extraExtensions: [])
                    && !ItemDisplay.isPackageDirectory(named: "Demo", extraExtensions: []),
                  "a package is detected as one, so its tile keeps the package icon (issue 3249)")
            let icon = NSImage(size: NSSize(width: 32, height: 32), flipped: false) { r in NSColor.systemPink.setFill(); r.fill(); return true }
            let set = NSWorkspace.shared.setIcon(icon, forFile: pics.path, options: [])
            check(set && ItemDisplay.hasOwnIcon(pics.path),
                  "a folder with an icon of its own is detected, so its tile keeps that icon (issue 3249)")
        }

        var crc = CRC32()
        crc.update(Data("123456789".utf8))
        check(crc.value == 0xCBF4_3926, "CRC32 gives the standard check value")
        check(PropertiesWindow.mode(0, giving: 6, shift: 6, folder: true) == 0o700
                && PropertiesWindow.mode(0o700, giving: 2, shift: 3, folder: true) == 0o730
                && PropertiesWindow.mode(0o755, giving: 0, shift: 0, folder: true) == 0o750,
              "a folder given any access lets the items in it be reached, one given none does not")
        check(PropertiesWindow.mode(0o644, giving: 6, shift: 3, folder: false) == 0o664
                && PropertiesWindow.mode(0o755, giving: 4, shift: 6, folder: false) == 0o555,
              "a file keeps its run bit when its access changes")
        check(PropertiesWindow.normalizedHash(" 0xAB-CD:ef 12 ") == "abcdef12", "a pasted hash is compared without spaces, dashes and 0x")
        let sample = """
            <!DOCTYPE NETSCAPE-Bookmark-file-1>
            <DL><p>
                <DT><H3 ADD_DATE="1" PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
                <DL><p>
                    <DT><A HREF="file:///Users/me/My%20Folder" ICON="data:x">My Folder</A>
                    <DT><H3>More</H3>
                    <DL><p>
                        <DT><A HREF="https://example.com/a?b=1&amp;c=2">Web &amp; more</A>
                    </DL><p>
                </DL><p>
                <DT><A HREF="file:///Applications">Apps</A>
            </DL><p>
            """
        let marks = Bookmarks.parse(sample)
        check(marks == [
            .link(name: "My Folder", target: "/Users/me/My Folder"),
            .folder(name: "More", children: [.link(name: "Web & more", target: "https://example.com/a?b=1&c=2")]),
            .link(name: "Apps", target: "/Applications"),
        ], "a browser's bookmark file is read, its toolbar folder first")
        check(Bookmarks.parse(Bookmarks.toHTML(marks)) == marks, "the bookmarks bar is written as a bookmark file that reads back the same")
        do {
            let linkWithIcon = Bookmark.link(name: "Docs", target: "/tmp/docs", icon: "star")
            let folderWithIcon = Bookmark.folder(name: "Work", children: [linkWithIcon], icon: "code")
            let encoder = JSONEncoder(), decoder = JSONDecoder()
            let encoded = try? encoder.encode([linkWithIcon, folderWithIcon])
            let decoded = encoded.flatMap { try? decoder.decode([Bookmark].self, from: $0) }
            check(decoded == [linkWithIcon, folderWithIcon] && decoded?[0].customIcon == "star" && decoded?[1].customIcon == "code",
                  "bookmarks with custom icons round-trip through JSON (issue 4065)")

            let legacyJSON = Data(#"[{"kind":"link","name":"Old","target":"/tmp/old"},{"kind":"folder","name":"Group","children":[]}]"#.utf8)
            let legacy = try? decoder.decode([Bookmark].self, from: legacyJSON)
            check(legacy?.count == 2 && legacy?[0].customIcon == nil && legacy?[1].customIcon == nil,
                  "legacy bookmarks JSON without icon decodes with nil customIcon (issue 4065)")

            let defaultJSON = (try? encoder.encode(Bookmark.link(name: "Plain", target: "/tmp/plain"))).flatMap { String(data: $0, encoding: .utf8) }
            check(defaultJSON != nil && defaultJSON?.contains("\"icon\"") == false,
                  "encoding a default bookmark omits the icon key (issue 4065)")

            check(linkWithIcon.renamed("Notes").customIcon == "star" && folderWithIcon.renamed("Projects").customIcon == "code",
                  "renaming a bookmark preserves its custom icon (issue 4065)")
            check(linkWithIcon.withIcon(nil).customIcon == nil && linkWithIcon.withIcon("").customIcon == nil,
                  "withIcon(nil) and withIcon(\"\") reset custom icon to default (issue 4065)")

            let bmDir = root.appendingPathComponent("bm-dir")
            let bmFile = root.appendingPathComponent("bm-file.txt")
            try? fm.createDirectory(at: bmDir, withIntermediateDirectories: true)
            try? "x".write(to: bmFile, atomically: true, encoding: .utf8)
            check(BookmarksBar.resolvedIcon(for: linkWithIcon) == "star"
                  && BookmarksBar.resolvedIcon(for: folderWithIcon) == "code"
                  && BookmarksBar.resolvedIcon(for: .link(name: "Dir", target: bmDir.path)) == "folder"
                  && BookmarksBar.resolvedIcon(for: .link(name: "File", target: bmFile.path)) == "file"
                  && BookmarksBar.resolvedIcon(for: .link(name: "Web", target: "https://example.com")) == "globe"
                  && BookmarksBar.resolvedIcon(for: .folder(name: "Grp", children: [])) == "folder-open",
                  "BookmarksBar.resolvedIcon uses custom icon or falls back to default (issue 4065)")

            let missingIcons = Bookmark.iconChoices.map(\.name).filter { name in
                let img = Icons.named(name)
                return img.size.width <= 0 || img.size.height <= 0 || img.representations.isEmpty
            }
            check(Bookmark.iconChoices.count == 20 && missingIcons.isEmpty,
                  "every Bookmark.iconChoices entry resolves to a non-empty icon (issue 4065)")
        }
        let sealed = root.appendingPathComponent("sealed")
        try? fm.createDirectory(at: sealed, withIntermediateDirectories: true)
        try? fm.setAttributes([.posixPermissions: 0o000], ofItemAtPath: sealed.path)
        let sealedText = PreviewPane.containsText(sealed)
        try? fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: sealed.path)
        check(sealedText == String(localized: "Unknown"), "the preview pane does not say 0 items for a folder that can't be listed")
        check(GitRepo.isValidBranchName("feature/new-look") && !GitRepo.isValidBranchName("bad name")
              && !GitRepo.isValidBranchName("a..b") && !GitRepo.isValidBranchName("-x") && !GitRepo.isValidBranchName("x.lock"),
              "a branch name is checked as git does")
        let tagged: [String: Set<String>] = ["red": ["/a", "/b"], "work": ["/b", "/c"], "done": ["/c"]]
        let tq = { (q: String) in TagQuery.eval(TagQuery.parse(TagQuery.expression(q) ?? ""), with: { tagged[$0] ?? [] }, all: { ["/a", "/b", "/c"] }) }
        check(tq("tag:red AND work") == ["/b"] && tq("tag:red OR work NOT done") == ["/a", "/b"] && tq("etiket:değil done") == ["/a", "/b"],
              "tag searches with AND, OR and NOT read left to right")
        let coreErrors: [Error] = [
            ArchiveError.Failed(message: "no"), FerryError.Io(message: "no"), FsError.Other(path: "/a", message: "no"),
        ]
        check(coreErrors.allSatisfy { $0.localizedDescription == "no" }, "an error of the Rust core is shown as its message")
        let held = root.appendingPathComponent("held.txt")
        try? "x".write(to: held, atomically: true, encoding: .utf8)
        let holder = Process()
        holder.executableURL = URL(fileURLWithPath: "/usr/bin/tail")
        holder.arguments = ["-f", held.path]
        holder.standardOutput = FileHandle.nullDevice
        try? holder.run()
        Thread.sleep(forTimeInterval: 0.3)
        check(Lockers.holders([held]).contains { $0.pid == holder.processIdentifier }, "\"Programs using it\" finds a program that has the file open")
        holder.terminate()
        // (Ferry itself is not started here: it would announce this Mac on the network)
        var presence = FerryPresence(chosen: .off)
        presence.forPage = true
        check(presence.now == .everyone && presence.chosen == .off, "the Ferry page shows this Mac to everyone and keeps the choice")
        presence.chosen = .trusted
        check(presence.now == .trusted, "a choice made on the Ferry page holds at once")
        let qa = QuickCommands.arguments("--open \"two words\" {selection} -C {folder}", folder: URL(fileURLWithPath: "/tmp/d"),
                                         selection: [URL(fileURLWithPath: "/a b"), URL(fileURLWithPath: "/c")])
        check((try? qa.get()) == ["--open", "two words", "/a b", "/c", "-C", "/tmp/d"], "a command's arguments get the folder and the selection")
        if case .failure(.noSelection) = QuickCommands.arguments("{selection}", folder: nil, selection: []) {
            check(true, "a command that needs a selection says so when there is none")
        } else { check(false, "a command that needs a selection says so when there is none") }

        // 0. the Git look-up ends at the disk's root and finds a repository from inside it (issue 429)
        check(GitRepo.repoRoot(URL(fileURLWithPath: "/")) == nil, "no repository above the root")
        do {
            let st = GitRepo.withSubmodulesClosed(["status", "--porcelain=v2", "--ignore-submodules=none", "--", "."])
            check(st.first == "status" && st.filter { $0.hasPrefix("--ignore-submodules") } == ["--ignore-submodules=dirty"] && st.suffix(3) == ["--porcelain=v2", "--", "."],
                  "a git status leaves submodules' work trees alone, whatever the caller asks (\(st))")
            check(GitRepo.withSubmodulesClosed(["status"]) == ["status", "--ignore-submodules=dirty"]
                  && GitRepo.withSubmodulesClosed(["fetch", "--ignore-submodules=none"]) == ["fetch", "--ignore-submodules=none"],
                  "only git status gets the submodule rule")
        }
        check(GitRepo.repoRoot(URL(string: "file:///../")!) == nil, "a URL above the root ends too")
        let repo = root.appendingPathComponent("repo")
        try? fm.createDirectory(at: repo.appendingPathComponent(".git"), withIntermediateDirectories: true)
        try? fm.createDirectory(at: repo.appendingPathComponent("src/deep"), withIntermediateDirectories: true)
        check(GitRepo.repoRoot(repo.appendingPathComponent("src/deep"))?.standardizedFileURL.path == repo.standardizedFileURL.path,
              "a folder in a repository finds its root")

        // 0-. Settings in categories (as on Windows since 2026-12-07): every setting the long pages
        // had is on exactly one sub-page, none twice, none lost; each category has a sub-page
        do {
            let before = SettingsContent.everyRow().compactMap(\.title).sorted()
            let after = SettingsPage.allCases.flatMap { SettingsContent.rows($0).compactMap(\.title) }.sorted()
            if before != after {
                let diff = Set(before + after).filter { t in before.filter { $0 == t }.count != after.filter { $0 == t }.count }
                print("settings not on exactly one sub-page: \(diff.sorted())")
            }
            check(before == after, "every setting is on exactly one sub-page of Settings")
            check(SettingsCategory.allCases.allSatisfy { !$0.pages.isEmpty }, "every Settings category has a sub-page")
        }

        // 0a. browsing a repository someone else made runs nothing its own settings name (a private
        // security report): its file monitor and its filters are programs git would start by itself
        if FileManager.default.isExecutableFile(atPath: AppSettings.gitProgram) {
            let evil = root.appendingPathComponent("evil-repo")
            let ran1 = root.appendingPathComponent("fsmonitor-ran"), ran2 = root.appendingPathComponent("filter-ran")
            try? fm.createDirectory(at: evil, withIntermediateDirectories: true)
            func git(_ a: [String]) {
                let p = Process()
                p.executableURL = URL(fileURLWithPath: AppSettings.gitProgram)
                p.arguments = a
                p.currentDirectoryURL = evil
                p.standardOutput = FileHandle.nullDevice
                p.standardError = FileHandle.nullDevice
                try? p.run()
                p.waitUntilExit()
            }
            git(["init", "-q"])
            try? "a\n".write(to: evil.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
            git(["-c", "user.name=t", "-c", "user.email=t@t", "add", "a.txt"])
            git(["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "a"])
            try? "a changed\n".write(to: evil.appendingPathComponent("a.txt"), atomically: true, encoding: .utf8)
            try? "* filter=evil\n".write(to: evil.appendingPathComponent(".gitattributes"), atomically: true, encoding: .utf8)
            git(["config", "core.fsmonitor", "touch '\(ran1.path)'; false"])
            git(["config", "filter.evil.clean", "touch '\(ran2.path)'; cat"])
            let info = GitRepo.info(evil), states = GitStatus.read(evil)
            check(!fm.fileExists(atPath: ran1.path) && !fm.fileExists(atPath: ran2.path),
                  "browsing a repository runs neither its file monitor nor its filters")
            check(info != nil && states?["a.txt"] == String(localized: "Modified"), "its branch and its changes are still read")
            let listed = { (s: String) in Data(s.replacingOccurrences(of: "|", with: "\0").utf8) }
            if case .success(let o) = GitRepo.overrides(from: listed("global|filter.lfs.clean|local|filter.x.smudge|command|core.untrackedcache|")) {
                check(o.contains("filter.x.clean=") && !o.contains("filter.lfs.clean="), "the repository's filters are switched off, the user's own are kept")
            } else { check(false, "the repository's filters are switched off, the user's own are kept") }
            if case .failure = GitRepo.overrides(from: listed("local|filter.a=b.clean|command|core.untrackedcache|")),
               case .failure = GitRepo.overrides(from: listed("local|filter.x.clean|")) {
                check(true, "a filter name that cannot be passed safely, or a cut listing, stops git")
            } else { check(false, "a filter name that cannot be passed safely, or a cut listing, stops git") }
        }

        // 0b. a two-finger swipe as macOS 26 sends it: a .began with no movement, movement on
        // .changed, the end as .cancelled (issue 430); and a vertical scroll that is not one
        func scroll(_ v: SwipeScrollView, _ phase: Int64, dx: Int32, dy: Int32 = 0) {
            guard let cg = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2, wheel1: dy, wheel2: dx, wheel3: 0) else { return }
            cg.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
            cg.setIntegerValueField(.scrollWheelEventScrollPhase, value: phase)
            if let e = NSEvent(cgEvent: cg) { v.scrollWheel(with: e) }
        }
        let sv = SwipeScrollView(frame: NSRect(x: 0, y: 0, width: 400, height: 300))
        sv.documentView = FlippedView(frame: NSRect(x: 0, y: 0, width: 400, height: 2000))
        var swiped: [Bool] = []
        sv.onSwipe = { swiped.append($0) }
        sv.canSwipe = { _ in true }
        let began: Int64 = 1, changed: Int64 = 2, ended: Int64 = 4, cancelled: Int64 = 8
        scroll(sv, began, dx: 0)
        for _ in 0..<5 { scroll(sv, changed, dx: 30) }
        scroll(sv, cancelled, dx: 0)
        check(swiped.count == 1, "a swipe that starts still and ends cancelled counts (\(swiped))")
        swiped = []
        scroll(sv, began, dx: 0)
        for _ in 0..<5 { scroll(sv, changed, dx: 4, dy: -40) }
        scroll(sv, ended, dx: 0)
        check(swiped.isEmpty, "a vertical scroll is not a swipe")
        scroll(sv, began, dx: 0)
        for _ in 0..<2 { scroll(sv, changed, dx: 20) }
        scroll(sv, ended, dx: 0)
        check(swiped.isEmpty, "a short sideways nudge is not a swipe")

        let package = root.appendingPathComponent("Sample.app")
        try? fm.createDirectory(at: package.appendingPathComponent("Contents"), withIntermediateDirectories: true)
        fm.createFile(atPath: package.appendingPathComponent("Contents/data.bin").path, contents: Data(count: 3_000_000))
        PropertiesWindow.show([package])
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
            let window = NSApp.windows.first { $0.windowController is PropertiesWindow && $0.title.contains("Sample") }
            func texts(_ v: NSView) -> [String] { ((v as? NSTextField).map { [$0.stringValue] } ?? []) + v.subviews.flatMap(texts) }
            let shown = window?.contentView.map(texts) ?? []
            func shows(_ size: UInt64) -> Bool { shown.contains { $0.hasPrefix(formatSize(bytes: size) + " (") } }
            check(shows(folderSize(path: package.path)) && shows(folderSizeWith(path: package.path, onDisk: true)) && !shows(0),
                  "Properties gives an app the same size and size on disk as the list, not 0 (\(shown))")
            window?.close()
        }

        // 0c. a full folder keeps room under its last row whose right click opens the
        // folder's own menu (Open in Terminal…): the inset below the document
        let room = SwipeScrollView(frame: NSRect(x: 0, y: 0, width: 400, height: 300))
        room.documentView = FlippedView(frame: NSRect(x: 0, y: 0, width: 400, height: 2000))
        room.automaticallyAdjustsContentInsets = false
        room.contentInsets = NSEdgeInsets(top: 4, left: 0, bottom: 4 + FileListController.tailRoom, right: 0)
        let roomWin = NSWindow(contentRect: room.frame, styleMask: [.borderless], backing: .buffered, defer: true)
        roomWin.contentView = room
        room.contentView.scroll(to: NSPoint(x: 0, y: 2000 - 300 + 4 + FileListController.tailRoom))
        room.reflectScrolledClipView(room.contentView)
        let below = room.hitTest(NSPoint(x: 200, y: 20))
        check(below != nil && below !== room.documentView, "the room under the last row is not a row (\(String(describing: below)))")
        let marker = NSMenu(title: "folder")
        room.emptyMenu = { marker }
        let click = NSEvent.mouseEvent(with: .rightMouseDown, location: NSPoint(x: 200, y: 20), modifierFlags: [], timestamp: 0,
            windowNumber: roomWin.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)
        check(click.map { room.menu(for: $0) === marker } ?? false, "a right click there opens the folder's menu")
        // 0d. light mode contrast and glass appearance (issue 682): active tabs, lenses and option
        // labels stay readable in light mode across Liquid Glass, Translucent and Solid materials
        do {
            let d = UserDefaults.standard
            let savedMaterial = d.object(forKey: "material")
            let savedWash = d.object(forKey: "surfaceWash")
            let savedAccent = d.object(forKey: "accent")
            let savedTheme = d.object(forKey: "theme")
            defer {
                if let savedMaterial { d.set(savedMaterial, forKey: "material") } else { d.removeObject(forKey: "material") }
                if let savedWash { d.set(savedWash, forKey: "surfaceWash") } else { d.removeObject(forKey: "surfaceWash") }
                if let savedAccent { d.set(savedAccent, forKey: "accent") } else { d.removeObject(forKey: "accent") }
                if let savedTheme { d.set(savedTheme, forKey: "theme") } else { d.removeObject(forKey: "theme") }
                Palette.invalidate()
            }
            d.set(50, forKey: "surfaceWash")
            d.set("", forKey: "accent")
            let lightHost = NSView()
            lightHost.appearance = NSAppearance(named: .aqua)
            let darkHost = NSView()
            darkHost.appearance = NSAppearance(named: .darkAqua)
            let darkWallpaper = Palette.hex(0x1E1E1E)
            let whiteBg = Palette.hex(0xFFFFFF)

            for mat in AppSettings.Material.allCases {
                d.set(mat.rawValue, forKey: "material")
                Palette.invalidate()
                let p = Palette.of(lightHost)
                check(!p.dark, "aqua view resolves light palette (\(mat.rawValue))")
                let baseBg: NSColor
                switch mat {
                case .glass:
                    baseBg = Palette.composite(p.windowBg, over: darkWallpaper)
                case .finder:
                    baseBg = Palette.hex(0xE6E6E6)
                case .solid:
                    baseBg = Palette.composite(p.windowBg, over: darkWallpaper)
                }
                let contentSurface = Palette.composite(p.contentBg, over: baseBg)
                let tabSurface = Palette.composite(mat == .glass ? p.tabActive.withAlphaComponent(0.65) : p.tabActive, over: baseBg)
                check(Palette.contrastRatio(p.text, over: tabSurface) >= 7.0, "light active tab text contrast (\(mat.rawValue))")
                check(Palette.contrastRatio(p.text, over: contentSurface) >= 7.0, "light option title contrast (\(mat.rawValue))")
                check(Palette.contrastRatio(p.textSecondary, over: contentSurface) >= 4.5, "light option detail contrast (\(mat.rawValue))")
                check(Palette.contrastRatio(p.textTertiary, over: whiteBg) >= 4.5, "light tertiary label contrast on white (\(mat.rawValue))")
            }

            d.set("glass", forKey: "material")
            Palette.invalidate()
            for hex in AppSettings.swatches {
                d.set(String(format: "#%06X", hex), forKey: "accent")
                Palette.invalidate()
                let p = Palette.of(lightHost)
                check(Palette.contrastRatio(p.accentText, over: p.accent) >= 4.5, String(format: "light accentText contrast on #%06X", hex))
            }

            let lightLens = LensView(cornerRadius: 8)
            lightLens.appearance = NSAppearance(named: .aqua)
            lightLens.applyAppearance()
            let darkLens = LensView(cornerRadius: 8)
            darkLens.appearance = NSAppearance(named: .darkAqua)
            darkLens.applyAppearance()
            check(lightLens.style == .regular, "light lens uses frosted regular glass")
            check(darkLens.style == .clear, "dark lens keeps clear glass")
            check(lightLens.tintColor == nil && darkLens.tintColor == nil, "plain lens stays untinted")
            check(Palette.of(darkHost).dark, "darkAqua view resolves dark palette")

            // 0e. single-row selection lens follows the accent colour and stays readable (issue 4830)
            let selLightLens = LensView(cornerRadius: 15, tinted: true)
            selLightLens.appearance = NSAppearance(named: .aqua)
            let selDarkLens = LensView(cornerRadius: 15, tinted: true)
            selDarkLens.appearance = NSAppearance(named: .darkAqua)
            d.set("#0078D4", forKey: "accent")
            Palette.invalidate()
            selLightLens.applyAppearance()
            selDarkLens.applyAppearance()
            let blueTint = selLightLens.tintColor?.usingColorSpace(.sRGB)
            let darkBlueTint = selDarkLens.tintColor?.usingColorSpace(.sRGB)
            check(blueTint != nil, "tinted light lens carries the accent colour")
            check(darkBlueTint != nil, "tinted dark lens carries the accent colour")
            d.set("#E3008C", forKey: "accent")
            Palette.invalidate()
            selLightLens.applyAppearance()
            selDarkLens.applyAppearance()
            let pinkTint = selLightLens.tintColor?.usingColorSpace(.sRGB)
            let darkPinkTint = selDarkLens.tintColor?.usingColorSpace(.sRGB)
            check(pinkTint != nil && pinkTint != blueTint, "tinted light lens updates when the accent colour changes")
            check(darkPinkTint != nil && darkPinkTint != darkBlueTint, "tinted dark lens updates when the accent colour changes")

            for (themeName, host, baseBg) in [
                ("light", lightHost, darkWallpaper),
                ("dark", darkHost, Palette.hex(0x141414)),
                ("black", darkHost, Palette.hex(0x000000)),
            ] {
                d.set(themeName, forKey: "theme")
                for hex in AppSettings.swatches + [0x003E8F] {
                    d.set(String(format: "#%06X", hex), forKey: "accent")
                    Palette.invalidate()
                    let p = Palette.of(host)
                    let surfaceBase = themeName == "light" ? Palette.composite(p.windowBg, over: baseBg) : baseBg
                    let contentSurface = Palette.composite(p.contentBg, over: surfaceBase)
                    let rowSurface = Palette.composite(p.lensSelectionTint, over: contentSurface)
                    check(Palette.contrastRatio(p.text, over: rowSurface) >= 4.5, String(format: "%@ tinted lens text contrast on #%06X", themeName, hex))
                    check(Palette.contrastRatio(p.textSecondary, over: rowSurface) >= 4.5, String(format: "%@ tinted lens secondary text contrast on #%06X", themeName, hex))
                }
            }
        }

        // 1. copy a file and a folder: both arrive whole
        Transfer(.copy, [a.appendingPathComponent("big.bin"), a.appendingPathComponent("folder")], into: b).start(window: nil) { made in
            check(made.count == 2, "copy reports two new items")
            check((try? Data(contentsOf: b.appendingPathComponent("big.bin")).count) == 3_000_000, "copied file is whole")
            check(fm.fileExists(atPath: b.appendingPathComponent("folder/inner/note.txt").path), "copied folder keeps its inside")
            // 2. undo the copy: the copies go to the Trash, the originals stay
            um.undo()
            check(!fm.fileExists(atPath: b.appendingPathComponent("big.bin").path), "undo copy removes the copy")
            check(fm.fileExists(atPath: a.appendingPathComponent("big.bin").path), "undo copy keeps the original")
            // 3. redo: they come back
            um.redo()
            check(fm.fileExists(atPath: b.appendingPathComponent("folder/inner/note.txt").path), "redo copy brings the copies back")
            // 4. a copy into its own folder is "name - Copy"
            Transfer(.copy, [a.appendingPathComponent("big.bin")], into: a).start(window: nil) { made in
                check(made.first?.lastPathComponent == "big - Copy.bin", "copy into its own folder is named “- Copy”")
                // 5. move within the volume, then undo it
                let note = b.appendingPathComponent("folder/inner/note.txt")
                Transfer(.move, [note], into: b).start(window: nil) { made in
                    check(fm.fileExists(atPath: b.appendingPathComponent("note.txt").path) && !fm.fileExists(atPath: note.path), "move puts it in its new place")
                    check(StatusCenter.shared.cards.first?.amounts.total == String(localized: "1 item"), "a move on one disk counts items, not bytes")
                    um.undo()
                    check(fm.fileExists(atPath: note.path) && !fm.fileExists(atPath: b.appendingPathComponent("note.txt").path), "undo move puts it back")
                    // 6. Trash and back
                    let pairs = (try? FileOps.trash([b.appendingPathComponent("big.bin")])) ?? []
                    FileUndo.shared.record(.moves(pairs), title: "Move to Trash")
                    check(!fm.fileExists(atPath: b.appendingPathComponent("big.bin").path), "trash takes it away")
                    um.undo()
                    check(fm.fileExists(atPath: b.appendingPathComponent("big.bin").path), "undo trash brings it back")
                    // 7. rename and back
                    let renamed = try? FileOps.rename(b.appendingPathComponent("big.bin"), to: "huge.bin")
                    if let renamed { FileUndo.shared.record(.moves([(from: renamed, to: b.appendingPathComponent("big.bin"))]), title: "Rename") }
                    check(um.undoMenuItemTitle.contains("Rename"), "Edit says what undo does (\(um.undoMenuItemTitle))")
                    um.undo()
                    check(fm.fileExists(atPath: b.appendingPathComponent("big.bin").path), "undo rename gives the old name back")
                    // 8. the Trash remembers where things came from, and puts them back
                    let pb = (try? FileOps.trash([b.appendingPathComponent("big.bin")])) ?? []
                    check(pb.count == 1 && TrashBin.origin(of: pb[0].from) == b.appendingPathComponent("big.bin"), "Trash remembers the origin")
                    if let t = pb.first { _ = try? TrashBin.putBack([(trashed: t.from, origin: t.to)]) }
                    check(fm.fileExists(atPath: b.appendingPathComponent("big.bin").path), "Put Back returns it")
                    // 8b. deleting for good: an item that is already gone is passed over, and two runs over the same items get on
                    let bin = root.appendingPathComponent("bin")
                    func fillBin() -> [URL] {
                        (0..<40).map { i in
                            let u = bin.appendingPathComponent("item\(i)")
                            try? fm.createDirectory(at: u.appendingPathComponent("inner"), withIntermediateDirectories: true)
                            for n in 0..<10 { fm.createFile(atPath: u.appendingPathComponent("inner/\(n)").path, contents: Data()) }
                            return u
                        }
                    }
                    func leftInBin() -> Int { (try? fm.contentsOfDirectory(atPath: bin.path))?.count ?? -1 }
                    var doomed = fillBin()
                    try? fm.removeItem(at: doomed[2])
                    let dangling = bin.appendingPathComponent("link")
                    try? fm.createSymbolicLink(atPath: dangling.path, withDestinationPath: "/nowhere/at-all")
                    doomed.append(dangling)
                    let passedOver = (try? TrashBin.delete(doomed)) != nil
                    check(passedOver && leftInBin() == 0, "deleting passes over an item that is gone and takes the rest, a link to nothing too (\(leftInBin()) left)")
                    let both = fillBin()
                    let failed = OSAllocatedUnfairLock(initialState: 0)
                    DispatchQueue.concurrentPerform(iterations: 2) { _ in
                        do { try TrashBin.delete(both) } catch { failed.withLock { $0 += 1 } }
                    }
                    let failures = failed.withLock { $0 }
                    check(failures == 0 && leftInBin() == 0, "two deletes of the same items at once both finish (\(failures) failed, \(leftInBin()) left)")
                    // 8c. an undo does what it can and says what it left: an item that is gone, and one whose old name is taken
                    func at(_ path: String) -> URL { root.appendingPathComponent("undo/" + path) }
                    func put(_ path: String, _ text: String) {
                        try? fm.createDirectory(at: at(path).deletingLastPathComponent(), withIntermediateDirectories: true)
                        fm.createFile(atPath: at(path).path, contents: Data(text.utf8))
                    }
                    func read(_ path: String) -> String? { try? String(contentsOf: at(path), encoding: .utf8) }
                    func moves(_ steps: [(String, String)]) -> FileOp { .moves(steps.map { (from: at($0.0), to: at($0.1)) }) }
                    for (path, text) in [("now/taken", "old"), ("now/free", "old"), ("was/taken", "new")] { put(path, text) }
                    let back = moves([("now/gone", "was/gone"), ("now/taken", "was/taken"), ("now/free", "was/free")])
                    let (inverse, missed) = FileOp.group([back, .trash([at("now")])]).perform()
                    check(missed.map(\.url.lastPathComponent) == ["gone", "taken"] && read("was/free") == "old",
                          "an undo puts back the items it can and names the others (\(missed.map(\.why)))")
                    check(read("was/taken") == "new" && read("now/taken") == "old",
                          "an undo overwrites nothing, and the folder of an item it left stays")
                    _ = inverse.perform()
                    check(read("now/free") == "old", "a redo moves the items the undo moved")
                    // 8d. a bulk rename of 1 to 2, 2 to 3 and 3 to 4, with one of them locked: no temporary name stays or is told
                    let steps = renamePlan(pairs: [("1", "2"), ("2", "3"), ("3", "4")].map { RenameStep(from: $0.0, to: $0.1) })
                    let rename = moves(steps.map { ("chain/" + $0.from, "chain/" + $0.to) })
                    for (n, files, left) in [("1", ["1=1", "3=2", "4=3"], ["1"]), ("2", ["1=1", "2=2", "3=3"], ["2", "1"])] {
                        try? fm.removeItem(at: at("chain"))
                        for n in ["1", "2", "3"] { put("chain/" + n, n) }
                        try? fm.setAttributes([.immutable: true], ofItemAtPath: at("chain/" + n).path)
                        let told = rename.perform().missed
                        try? fm.setAttributes([.immutable: false], ofItemAtPath: at("chain/" + n).path)
                        let names = (try? fm.contentsOfDirectory(atPath: at("chain").path).sorted()) ?? []
                        let found = names.map { $0 + "=" + (read("chain/" + $0) ?? "") }
                        check(found == files && told.map(\.url.lastPathComponent) == left && !told.contains { $0.why.contains(".tmp") },
                              "a bulk rename with “\(n)” locked (\(found), \(told.map(\.why)))")
                    }
                    // 8e. New Folder with Selection, undone, and another folder has its name when it is redone
                    put("picked/item", "i")
                    let again = FileOp.group([moves([("picked/item", "item")]), .trash([at("picked")])]).perform().inverse
                    put("picked/other", "o")
                    check(again.perform().missed.count == 1 && read("item") == "i",
                          "a redo puts nothing into another folder that has the name")
                    try? fm.removeItem(at: at("picked"))
                    check(again.perform().missed.isEmpty && read("picked/item") == "i", "a redo puts the items back once the name is free")
                    // 8f. two items of one name moved with Replace: a was replaced by b, and is in the Trash (bin)
                    for (path, text) in [("there/x", "b"), ("b/x", "new"), ("bin/a", "a"), ("bin/old", "old")] { put(path, text) }
                    let replaced = [("there/x", "b/x"), ("bin/a", "there/x"), ("there/x", "a/x"), ("bin/old", "there/x")]
                    _ = FileOp.group(replaced.map { moves([$0]) }).perform()
                    check(read("there/x") == "b", "an undo puts no item in the place of another one of its name")
                    _ = FileOp.group([moves([("bin/a", "there/x")]), .trash([at("there/x")]), moves([("bin/old", "there/x")])]).perform()
                    check(read("there/x") == "b", "an undo sends no item to the Trash in place of one it could not put back")
                    // 8g. New Folder with Selection, redone and undone, and an item in the folder can't go back
                    for (path, text) in [("into/item", "mine"), ("home/item", "new")] { put(path, text) }
                    _ = FileOp.group([moves([("into/item", "home/item")]), moves([("into", "bin/into")])]).perform()
                    check(read("into/item") == "mine", "an undo sends no folder to the Trash with an item that could not go back")
                    // 9. the organizer: pictures into Pictures/, then ⌘Z brings them back
                    let inbox = root.appendingPathComponent("inbox")
                    try? fm.createDirectory(at: inbox, withIntermediateDirectories: true)
                    for n in ["one.jpg", "two.png", "note.txt"] { fm.createFile(atPath: inbox.appendingPathComponent(n).path, contents: Data("x".utf8)) }
                    let rule = Organizer.Rule(id: 1, name: "Pictures", enabled: true, folder: inbox.path, subfolders: false, join: "all",
                                              conditions: [.init(type: "kind", kinds: ["image"])], action: .init(type: "move_to", folder: "Pictures"), auto: false)
                    let plan = Organizer.plan(Organizer.json([rule]), only: nil)
                    check(plan?.steps.count == 2, "organizer plans the two pictures (\(plan?.steps.count ?? -1))")
                    if let plan { Organizer.execute(plan, quiet: true) }
                    // 9b. what can't go to the Trash is said, and only what went there can be undone
                    let shut = root.appendingPathComponent("read-only"), loose = root.appendingPathComponent("loose.txt")
                    let keep = shut.appendingPathComponent("keep.txt")
                    try? fm.createDirectory(at: shut, withIntermediateDirectories: true)
                    for u in [keep, loose] { fm.createFile(atPath: u.path, contents: Data("x".utf8)) }
                    try? fm.setAttributes([.posixPermissions: 0o555], ofItemAtPath: shut.path)
                    let r = FileOps.trashKeepingNoTrash([loose, keep])
                    check(r.moved.map(\.to) == [loose], "what went to the Trash before an error can still be undone")
                    let trashList = FileListController()
                    var said = ""
                    trashList.onError = { said = $0 }
                    trashList.trash([keep])
                    DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
                        check(fm.fileExists(atPath: inbox.appendingPathComponent("Pictures/one.jpg").path), "organizer moved the pictures")
                        check(fm.fileExists(atPath: inbox.appendingPathComponent("note.txt").path), "organizer left the text file")
                        check(said.contains("keep.txt"), "a file that can't go to the Trash is said (\(said))")
                        check(um.undoMenuItemTitle.contains(String(localized: "Organize")), "a failed Move to Trash leaves nothing to undo")
                        try? fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: shut.path)
                        um.undo()
                        check(fm.fileExists(atPath: inbox.appendingPathComponent("one.jpg").path), "undo puts the pictures back")
                        // 10. a paused copy writes nothing until it is resumed (issue 322)
                        let c = root.appendingPathComponent("c")
                        try? fm.createDirectory(at: c, withIntermediateDirectories: true)
                        let paused = Transfer(.copy, [a.appendingPathComponent("big.bin")], into: c)
                        paused.paused = true
                        // the folder's one file (5 bytes) is cloned, the next item can't be read
                        let shut = root.appendingPathComponent("shut.txt")
                        fm.createFile(atPath: shut.path, contents: Data("shut".utf8), attributes: [.posixPermissions: 0])
                        Transfer(.copy, [a.appendingPathComponent("folder"), shut], into: c).start(window: nil) { _ in }
                        let failed = StatusCenter.shared.cards.first
                        paused.start(window: nil) { made in
                            check(made.count == 1 && fm.fileExists(atPath: c.appendingPathComponent("big.bin").path), "a resumed copy finishes")
                            // 11. dragged out of an archive: to another app (a promise) and within the app
                            let zip = root.appendingPathComponent("drag.zip")
                            let p = Process()
                            p.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
                            p.arguments = ["-c", "-k", a.appendingPathComponent("folder").path, zip.path]
                            try? p.run()
                            p.waitUntilExit()
                            guard let arc = try? Archive.open(path: zip.path, password: nil) else {
                                check(false, "a test archive opens")
                                return finish(root)
                            }
                            let out = root.appendingPathComponent("out"), d = root.appendingPathComponent("d")
                            try? fm.createDirectory(at: out, withIntermediateDirectories: true)
                            try? fm.createDirectory(at: d, withIntermediateDirectories: true)
                            let promise = ArchiveDrag.provider(arc, inner: "inner/note.txt", isDir: false)
                            var promiseError: Error? = CocoaError(.fileWriteUnknown)
                            ArchivePromises.shared.filePromiseProvider(promise, writePromiseTo: out.appendingPathComponent("note.txt")) { promiseError = $0 }
                            check(promiseError == nil && (try? String(contentsOf: out.appendingPathComponent("note.txt"), encoding: .utf8)) == "hello",
                                  "a member dragged to another app is written there")
                            ArchiveDrag.current = .init(archive: arc, inner: ["inner"])
                            ArchiveDrag.drop(into: d, window: nil)
                            ArchiveDrag.current = nil
                            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
                                check(fm.fileExists(atPath: d.appendingPathComponent("inner/note.txt").path), "a folder dragged out of an archive arrives whole")
                                unreadable(root) { links(root) { inside(root) { symlinkBadge(root) { dualPaneMove(root) { closedWindowFreed(root) { besideName(root) { replacedPicture(root) { folderAlias(root) { ownFolderIcon(root) { listWheel(root) { hyperSearch(root) { columnsRows(root) { scrollBars(root) { dropOnPicture(root) { dropInGap(root) { showInOpenTab(root) { searchText(root) { foreignDropPromises(root) { tagDots(root) { renameTarget(root) { refusedName(root) { reopenedFolder(root) { keysWhileRenaming(root) { settingsSearch { finish(root) } } } } } } } } } } } } } } } } } } } } } } } } }
                            }
                        }
                        DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
                            check(!fm.fileExists(atPath: c.appendingPathComponent("big.bin").path), "a paused copy writes nothing")
                            check(failed?.done == 5, "a cloned file counts as arrived")
                            paused.paused = false
                        }
                    }
                }
            }
        }
    }

    /// Runs hdiutil (a test disk image: another volume, so moves copy and then delete).
    private static func hdiutil(_ args: [String]) -> Bool {
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/hdiutil")
        p.arguments = args
        p.standardOutput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        guard (try? p.run()) != nil else { return false }
        p.waitUntilExit()
        return p.terminationStatus == 0
    }

    /// 12. what can't be copied stops the copy, and a move to another disk keeps its source
    /// (issue 712): a folder holding a file nobody may read, copied, then moved onto an exFAT
    /// disk image; readable again, the move goes through. Undo takes back what was done before.
    private static func unreadable(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default
        let src = root.appendingPathComponent("locked"), to = root.appendingPathComponent("e")
        let secret = src.appendingPathComponent("sub/secret.txt")
        try? fm.createDirectory(at: secret.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? fm.createDirectory(at: to, withIntermediateDirectories: true)
        fm.createFile(atPath: src.appendingPathComponent("a.txt").path, contents: Data("a".utf8))
        fm.createFile(atPath: secret.path, contents: Data("s".utf8), attributes: [.posixPermissions: 0])
        func readable() { try? fm.setAttributes([.posixPermissions: 0o644], ofItemAtPath: secret.path) }
        func names(_ dir: URL) -> [String] {
            ((try? fm.contentsOfDirectory(atPath: dir.path)) ?? []).filter { !$0.hasPrefix(".") }.sorted()
        }
        let whole = root.appendingPathComponent("whole"), twin = root.appendingPathComponent("twin/whole")
        for d in [whole, twin] { try? fm.createDirectory(at: d, withIntermediateDirectories: true) }
        let um = FileUndo.shared.manager
        um.removeAllActions()
        var copied = false
        Transfer(.copy, [whole, twin], into: to).start(window: nil) { _ in }
        for items in [[src], [secret]] {
            Transfer(.copy, items, into: to).start(window: nil) { _ in copied = true }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
            check(!copied, "a copy that can't read a file does not finish as done")
            check(names(to).contains("whole (2)") && names(to.appendingPathComponent("whole")).isEmpty, "a folder is not copied into another one of its name")
            // the user gives the name of the incomplete copy to another folder
            let theirs = to.appendingPathComponent("locked")
            try? fm.removeItem(at: theirs)
            try? fm.createDirectory(at: theirs, withIntermediateDirectories: true)
            for _ in 1...2 { um.undo() }
            check(names(to) == ["locked"], "undo takes back what a failed copy made, and nothing else")
            check(!um.canUndo, "a copy that made nothing leaves nothing to undo")
            // (out of the Trash again)
            for _ in 1...2 { um.redo() }
            check(names(to) == ["locked", "whole", "whole (2)"], "redo brings back what a failed copy made")
            um.removeAllActions()
            let image = root.appendingPathComponent("disk.dmg"), volume = root.appendingPathComponent("volume")
            guard hdiutil(["create", "-size", "8m", "-fs", "ExFAT", "-volname", "RFTEST", image.path]),
                  hdiutil(["attach", "-nobrowse", "-mountpoint", volume.path, image.path]) else {
                check(false, "a test disk image mounts")
                readable()
                return done()
            }
            var moved = false
            Transfer(.move, [whole, src], into: volume).start(window: nil) { _ in moved = true }
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
                check(!moved && fm.fileExists(atPath: secret.path), "a move to another disk that can't copy a file keeps its source")
                check(names(volume) == ["locked", "whole"], "a move to another disk that fails keeps what it moved")
                um.undo()
                // (that undo copies beside the main queue and answers there, so it is waited for with that free)
                Task { @MainActor in
                    for _ in 0..<200 where FileUndo.shared.running > 0 { try? await Task.sleep(for: .milliseconds(50)) }
                    check(names(volume).isEmpty && fm.fileExists(atPath: whole.path), "undo takes back a move that failed")
                    readable()
                    try? fm.removeItem(at: volume.appendingPathComponent("locked"))
                    var made: [URL] = []
                    Transfer(.move, [src], into: volume).start(window: nil) { made = $0 }
                    DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
                        check(made.count == 1 && !fm.fileExists(atPath: src.path)
                              && (try? String(contentsOf: volume.appendingPathComponent("locked/sub/secret.txt"), encoding: .utf8)) == "s",
                              "a move to another disk that copied everything deletes its source")
                        _ = hdiutil(["detach", volume.path])
                        stopped(root, then: done)
                    }
                }
            }
        }
    }

    /// 12b. Stop deletes only what the copy wrote. While four copies of a folder run, another folder takes the name of
    /// the first, and a file is put into the second. The fourth goes on, and finds another file where its next one goes.
    private static func stopped(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default
        let dir = root.appendingPathComponent("stop"), src = dir.appendingPathComponent("Photos"), files = ["1.bin", "2.bin"]
        let to = ["taken", "shared", "plain", "next"].map { dir.appendingPathComponent($0 + "/Photos") }
        let theirs = dir.appendingPathComponent("theirs/Photos"), twice = dir.appendingPathComponent("twice")
        for d in [src, theirs, twice] + to.map({ $0.deletingLastPathComponent() }) {
            try? fm.createDirectory(at: d, withIntermediateDirectories: true)
        }
        for n in files {
            try? Data(repeating: 7, count: 12_000_000).write(to: src.appendingPathComponent(n))
            fm.createFile(atPath: theirs.appendingPathComponent(n).path, contents: Data("m".utf8))
        }
        func text(_ u: URL) -> String? { try? String(contentsOf: u, encoding: .utf8) }
        // (with a speed limit the bytes are written, not cloned: each file takes a second and a half)
        let limit = AppSettings.copyLimit
        AppSettings.copyLimit = 8
        let copies = to.map { Transfer(.copy, [src], into: $0.deletingLastPathComponent()) }
        for c in copies { c.start(window: nil) { _ in } }
        AppSettings.copyLimit = limit
        Transfer(.copy, [theirs, src], into: twice).start(window: nil) { _ in }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
            check(to.allSatisfy { fm.fileExists(atPath: $0.path) }, "the copies are part-way")
            check((try? fm.contentsOfDirectory(atPath: twice.appendingPathComponent("Photos").path).sorted()) == files,
                  "a folder is not copied into another one of its name")
            try? fm.moveItem(at: to[0], to: dir.appendingPathComponent("aside"))
            try? fm.moveItem(at: theirs, to: to[0])
            let mine = to[1].appendingPathComponent("mine.txt")
            let next = files.map { to[3].appendingPathComponent($0) }.first { !fm.fileExists(atPath: $0.path) }
            for u in [mine, next] { if let u { fm.createFile(atPath: u.path, contents: Data("m".utf8)) } }
            for c in copies.dropLast() { c.cancelled = true }
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
                check(files.allSatisfy { text(to[0].appendingPathComponent($0)) == "m" },
                      "Stop leaves another folder of the name alone")
                check(fm.fileExists(atPath: mine.path), "Stop deletes nothing when something else is in the new folder")
                check(!fm.fileExists(atPath: to[2].path), "Stop deletes a half copied folder")
                check(next.flatMap(text) == "m", "a copy with a speed limit does not overwrite a file that is there by then")
                replacing(root) { sameNames(root, then: done) }
            }
        }
    }

    /// 12c. Replace keeps the old item until the new one is whole: after Stop or a failure it is there as it was, with nothing
    /// to undo. One that ends sends it to the Trash, and undo brings it back.
    private static func replacing(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default, um = FileUndo.shared.manager
        let from = root.appendingPathComponent("replace/from"), to = root.appendingPathComponent("replace/to")
        func put(_ path: String, _ text: String) {
            let u = root.appendingPathComponent("replace/" + path)
            try? fm.createDirectory(at: u.deletingLastPathComponent(), withIntermediateDirectories: true)
            fm.createFile(atPath: u.path, contents: Data(text.utf8))
        }
        func read(_ dir: URL, _ path: String) -> String? { try? String(contentsOf: dir.appendingPathComponent(path), encoding: .utf8) }
        func names(_ dir: URL) -> [String] { ((try? fm.contentsOfDirectory(atPath: dir.path)) ?? []).filter { !$0.hasPrefix("._") }.sorted() }
        func lock(_ u: URL, _ on: Bool) { try? fm.setAttributes([.immutable: on], ofItemAtPath: u.path) }
        func chmod(_ args: String...) {
            let p = Process()
            p.executableURL = URL(fileURLWithPath: "/bin/chmod")
            p.arguments = args
            try? p.run()
            p.waitUntilExit()
        }
        func replace(_ kind: Transfer.Kind, _ items: [String], into dir: URL, midway: ((Transfer) -> Void)? = nil) async {
            await replace(kind, items.map(from.appendingPathComponent), into: dir, midway: midway)
        }
        func replace(_ kind: Transfer.Kind, _ items: [URL], into dir: URL, midway: ((Transfer) -> Void)? = nil) async {
            um.removeAllActions()
            ConflictDialog.answer = .replace
            let t = Transfer(kind, items, into: dir)
            t.start(window: nil) { _ in }
            let card = StatusCenter.shared.cards.first
            if let midway {
                try? await Task.sleep(for: .seconds(1.2))
                midway(t)
            }
            for _ in 0..<200 where card?.state == .running { try? await Task.sleep(for: .milliseconds(50)) }
            ConflictDialog.answer = nil
        }
        Task { @MainActor in
            // stopped halfway (with a speed limit the bytes are written, not cloned)
            put("from/big.bin", String(repeating: "n", count: 30_000_000))
            put("to/big.bin", "old")
            let limit = AppSettings.copyLimit
            AppSettings.copyLimit = 5
            await replace(.copy, ["big.bin"], into: to) { t in
                check(read(to, "big.bin") == "old", "Replace: the old file is there until the new one is whole")
                t.cancelled = true
            }
            AppSettings.copyLimit = limit
            check(names(to) == ["big.bin"] && read(to, "big.bin") == "old" && !um.canUndo, "Replace, then Stop: the old file is there, and nothing else (\(names(to)))")
            // the same with a folder out of an archive, whose links are looked at again: those of the old folder are not its to delete
            let out = ArchiveStore.scratchFolder(), env = out.appendingPathComponent("env"), old = to.appendingPathComponent("env")
            func isLink(_ u: URL) -> Bool { (try? fm.destinationOfSymbolicLink(atPath: u.path)) != nil }
            for dir in [env, old] {
                try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
                try? fm.createSymbolicLink(atPath: dir.appendingPathComponent("python").path, withDestinationPath: "/usr/bin/python3")
            }
            fm.createFile(atPath: env.appendingPathComponent("big.bin").path, contents: Data(repeating: 7, count: 30_000_000))
            AppSettings.copyLimit = 5
            await replace(.copy, [env], into: to) { $0.cancelled = true }
            AppSettings.copyLimit = limit
            check(isLink(old.appendingPathComponent("python")) && !um.canUndo, "Replace by a folder out of an archive, then Stop: the old folder keeps its links")
            await replace(.copy, [env], into: to)
            check(names(old) == ["big.bin"], "and once replaced, a link that leads out of the folder is gone (\(names(old)))")
            um.removeAllActions()
            try? fm.removeItem(at: old)
            // a locked old item is said before the copy
            lock(to.appendingPathComponent("big.bin"), true)
            AppSettings.copyLimit = 5
            let began = Date()
            await replace(.copy, ["big.bin"], into: to)
            AppSettings.copyLimit = limit
            check(Date().timeIntervalSince(began) < 2 && read(to, "big.bin") == "old", "Replace of a locked file fails before anything is copied")
            lock(to.appendingPathComponent("big.bin"), false)
            // a copy that fails, with a locked file copied by then
            for (path, text) in [("from/A/1", "new"), ("from/A/2", "new"), ("to/A/own", "old")] { put(path, text) }
            lock(from.appendingPathComponent("A/1"), true)
            try? fm.setAttributes([.posixPermissions: 0], ofItemAtPath: from.appendingPathComponent("A/2").path)
            await replace(.copy, ["A"], into: to)
            check(names(to) == ["A", "big.bin"] && names(to.appendingPathComponent("A")) == ["own"] && !um.canUndo,
                  "Replace with a folder that can’t be read whole: the old one is there, and nothing else (\(names(to)))")
            lock(from.appendingPathComponent("A/1"), false)
            // a move on one disk that can't be made
            put("from/l.txt", "new")
            put("to/l.txt", "old")
            lock(from.appendingPathComponent("l.txt"), true)
            await replace(.move, ["l.txt"], into: to)
            check(read(to, "l.txt") == "old" && read(from, "l.txt") == "new" && !um.canUndo, "Replace by a move that fails: the old file is back")
            // a locked file, and a folder that may not be renamed (as Documents)
            put("from/kept/in.txt", "new")
            put("to/kept/in.txt", "old")
            chmod("+a", "group:everyone deny delete", from.appendingPathComponent("kept").path)
            await replace(.copy, ["l.txt", "kept"], into: to)
            let locked = (try? fm.attributesOfItem(atPath: to.appendingPathComponent("l.txt").path))?[.immutable] as? Bool
            check(read(to, "l.txt") == "new" && locked == true && read(to, "kept/in.txt") == "new", "Replace by a locked file, and by a folder that may not be renamed")
            check((try? fm.moveItem(at: to.appendingPathComponent("kept"), to: to.appendingPathComponent("renamed"))) == nil, "and the rule on the folder came along")
            for dir in [from, to] {
                lock(dir.appendingPathComponent("l.txt"), false)
                chmod("-N", dir.appendingPathComponent("kept").path)
            }
            um.undo()
            check(read(to, "l.txt") == "old" && read(to, "kept/in.txt") == "old", "undo brings back what was replaced")
            um.redo()
            check(read(to, "l.txt") == "new" && read(to, "kept/in.txt") == "new", "and redo replaces it again")
            um.removeAllActions()
            // onto another disk, by a move (exFAT keeps extended attributes in files of their own)
            let image = root.appendingPathComponent("replace.dmg"), volume = root.appendingPathComponent("replaceVolume")
            guard hdiutil(["create", "-size", "8m", "-fs", "ExFAT", "-volname", "RFREPL", image.path]),
                  hdiutil(["attach", "-nobrowse", "-mountpoint", volume.path, image.path]) else {
                check(false, "a test disk image mounts")
                return done()
            }
            fm.createFile(atPath: volume.appendingPathComponent("l.txt").path, contents: Data("old".utf8))
            await replace(.move, ["l.txt"], into: volume)
            check(read(volume, "l.txt") == "new" && names(from) == ["A", "big.bin", "kept"] && !names(volume).contains { $0.hasSuffix(".part") },
                  "Replace by a move to another disk (\(names(volume)))")
            um.undo()
            // (it copies to the other disk beside the main thread)
            for _ in 0..<200 where FileUndo.shared.running > 0 { try? await Task.sleep(for: .milliseconds(50)) }
            check(read(volume, "l.txt") == "old" && read(from, "l.txt") == "new", "and undo takes both back")
            um.removeAllActions()
            _ = hdiutil(["detach", "-force", volume.path])
            done()
        }
    }

    /// 12d. two items of one name, from two folders, both arrive, whatever is done with an item of that name that is there already.
    private static func sameNames(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default, um = FileUndo.shared.manager
        func texts(_ dir: URL) -> [String: String] {
            var out: [String: String] = [:]
            for n in (try? fm.contentsOfDirectory(atPath: dir.path)) ?? [] { out[n] = try? String(contentsOf: dir.appendingPathComponent(n), encoding: .utf8) }
            return out
        }
        Task { @MainActor in
            for kind in [Transfer.Kind.copy, .move] {
                for (answer, want) in [(nil, ["x.txt": "p", "x (2).txt": "q"]), (.replace, ["x.txt": "p", "x (2).txt": "q"]),
                                       (.keepBoth, ["x.txt": "old", "x (2).txt": "p", "x (3).txt": "q"]), (.skip, ["x.txt": "old"])] as [(Resolve?, [String: String])] {
                    let what = "\(kind), \(answer.map { "\($0)" } ?? "no such name there")", dir = root.appendingPathComponent("same-names/" + what)
                    let from = ["p", "q"].map(dir.appendingPathComponent), to = dir.appendingPathComponent("to")
                    for d in from + [to] { try? fm.createDirectory(at: d, withIntermediateDirectories: true) }
                    for d in from { try? d.lastPathComponent.write(to: d.appendingPathComponent("x.txt"), atomically: true, encoding: .utf8) }
                    if answer != nil { try? "old".write(to: to.appendingPathComponent("x.txt"), atomically: true, encoding: .utf8) }
                    let before = (from + [to]).map(texts)
                    um.removeAllActions()
                    ConflictDialog.answer = answer
                    Transfer(kind, from.map { $0.appendingPathComponent("x.txt") }, into: to).start(window: nil) { _ in }
                    let card = StatusCenter.shared.cards.first
                    for _ in 0..<100 where card?.state == .running { try? await Task.sleep(for: .milliseconds(20)) }
                    ConflictDialog.answer = nil
                    let gone = kind == .move && answer != .skip
                    check(texts(to) == want && from.map(texts) == (gone ? [[:], [:]] : Array(before.prefix(2))),
                          "two items of one name both arrive (\(what)): \(texts(to))")
                    if um.canUndo { um.undo() }
                    check((from + [to]).map(texts) == before, "and undo puts all back (\(what))")
                }
            }
            um.removeAllActions()
            done()
        }
    }

    /// 13. links are checked as links: a folder holding a link to nothing arrives whole on an
    /// APFS image, so its move removes the source, and a copy of it back passes Check copies.
    private static func links(_ root: URL, then done: @escaping () -> Void) {
        archiveLinks(root) { diskLinks(root) { quitting(root, then: done) } }
    }

    /// 13c. quitting during a copy asks, and waits until what is half copied is gone.
    private static func quitting(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default
        let big = root.appendingPathComponent("quit.bin"), to = root.appendingPathComponent("quit"), there = to.appendingPathComponent("quit.bin")
        try? Data(repeating: 7, count: 30_000_000).write(to: big)
        try? fm.createDirectory(at: to, withIntermediateDirectories: true)
        func until(_ seconds: Double, _ ready: () -> Bool) async {
            let end = Date().addingTimeInterval(seconds)
            while !ready(), Date() < end { try? await Task.sleep(for: .milliseconds(50)) }
        }
        Task { @MainActor in
            let limit = AppSettings.copyLimit
            AppSettings.copyLimit = 5
            let copy = Transfer(.copy, [big], into: to)
            copy.start(window: nil) { _ in }
            AppSettings.copyLimit = limit
            await until(5) { fm.fileExists(atPath: there.path) }
            var titles: [String] = [], went: Bool?
            @MainActor func quit(_ answer: Bool) async {
                (titles, went) = ([], nil)
                Quit.answer = { titles = $0; return answer }
                Quit.stopWork { went = $0 }
                await until(8) { went != nil }
                Quit.answer = nil
            }
            await quit(false)
            check(went == false && titles.count == 1 && titles[0].contains("quit.bin") && !copy.cancelled, "quitting asks about the copy, and Keep going lets it go on (\(titles))")
            await quit(true)
            check(went == true && copy.cancelled && RunningWork.current.isEmpty && !fm.fileExists(atPath: there.path) && fm.fileExists(atPath: big.path),
                  "Stop and Quit waits until the half copied item is gone")
            // a Replace is written under a hidden name, and the old item keeps its own until the end
            func inside() -> [String] { ((try? fm.contentsOfDirectory(atPath: to.path)) ?? []).sorted() }
            fm.createFile(atPath: there.path, contents: Data("old".utf8))
            AppSettings.copyLimit = 5
            ConflictDialog.answer = .replace
            Transfer(.copy, [big], into: to).start(window: nil) { _ in }
            AppSettings.copyLimit = limit
            await until(5) { inside().count == 2 }
            ConflictDialog.answer = nil
            let during = inside()
            await quit(true)
            check(during.count == 2 && during[0].hasSuffix(".rustyfiles.part") && went == true && RunningWork.current.isEmpty
                  && inside() == ["quit.bin"] && (try? String(contentsOf: there, encoding: .utf8)) == "old",
                  "Stop and Quit during a Replace removes the hidden copy, and the old file stays (\(during), \(inside()))")
            let stuck = RunningWork("stuck") {}, patience = Quit.patience
            Quit.patience = 0.5
            await quit(true)
            check(went == true && !RunningWork.current.isEmpty, "a copy that does not end keeps the app open for a moment only")
            Quit.answer = { _ in false }
            let asks = AppDelegate.shared.applicationShouldTerminate(NSApp)
            // (its question is answered with "Keep going")
            try? await Task.sleep(for: .milliseconds(300))
            Quit.settled = true
            check(asks == .terminateLater && AppDelegate.shared.applicationShouldTerminate(NSApp) == .terminateNow, "a restart for an update that was agreed to is not asked about again")
            Quit.settled = false
            Quit.answer = nil
            Quit.patience = patience
            stuck.end()
            await quit(false)
            check(went == true && titles.isEmpty, "with nothing running, quitting asks nothing")
            done()
        }
    }

    private static func diskLinks(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default
        let src = root.appendingPathComponent("links")
        try? fm.createDirectory(at: src, withIntermediateDirectories: true)
        fm.createFile(atPath: src.appendingPathComponent("f.txt").path, contents: Data("f".utf8))
        try? fm.createSymbolicLink(atPath: src.appendingPathComponent("to-f").path, withDestinationPath: "f.txt")
        try? fm.createSymbolicLink(atPath: src.appendingPathComponent("to-nothing").path, withDestinationPath: "/nonexistent")
        let image = root.appendingPathComponent("apfs.dmg"), volume = root.appendingPathComponent("apfs")
        guard hdiutil(["create", "-size", "20m", "-fs", "APFS", "-volname", "RFTEST2", image.path]),
              hdiutil(["attach", "-nobrowse", "-mountpoint", volume.path, image.path]) else {
            check(false, "a test APFS image mounts")
            return done()
        }
        var made: [URL] = []
        Transfer(.move, [src], into: volume).start(window: nil) { made = $0 }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
            let link = try? fm.destinationOfSymbolicLink(atPath: volume.appendingPathComponent("links/to-nothing").path)
            check(made.count == 1 && !fm.fileExists(atPath: src.path) && link == "/nonexistent",
                  "a move to another disk of a folder holding a link to nothing goes through")
            // Check copies (full) on for this one copy back: the copy is read through, the links compared as links
            let d = UserDefaults.standard, was = d.object(forKey: "verifyCopies")
            d.set("full", forKey: "verifyCopies")
            var back: [URL] = []
            Transfer(.copy, [volume.appendingPathComponent("links")], into: root).start(window: nil) { back = $0 }
            if let was { d.set(was, forKey: "verifyCopies") } else { d.removeObject(forKey: "verifyCopies") }
            // (more than the image holds: copyfile deletes the file it could not finish)
            let huge = root.appendingPathComponent("huge.bin")
            try? Data(repeating: 7, count: 25_000_000).write(to: huge)
            Transfer(.copy, [huge], into: volume).start(window: nil) { _ in }
            let full = StatusCenter.shared.cards.first
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
                check(back.count == 1 && fm.fileExists(atPath: src.appendingPathComponent("f.txt").path),
                      "a checked copy of a folder holding a link to nothing goes through")
                check(full?.state != .running && full?.done == 0, "a file that did not fit has not arrived")
                _ = hdiutil(["detach", volume.path])
                done()
            }
        }
    }

    private final class LeftOutTold: LeftOutListener, @unchecked Sendable {
        private let lock = NSLock()
        private var told: [String] = []
        var lines: [String] { lock.withLock { told } }
        func linksLeftOut(place: String, count: UInt64) { lock.withLock { told.append("\(place) \(count)") } }
    }

    /// 13b. links and permissions out of an archive: one link leads to a file beside it, one out of the folder.
    private static func archiveLinks(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default
        let src = root.appendingPathComponent("packed"), zip = root.appendingPathComponent("packed.zip"), out = root.appendingPathComponent("unpacked")
        try? fm.createDirectory(at: src, withIntermediateDirectories: true)
        fm.createFile(atPath: src.appendingPathComponent("run.sh").path, contents: Data("ok".utf8), attributes: [.posixPermissions: 0o755])
        try? fm.createSymbolicLink(atPath: src.appendingPathComponent("in").path, withDestinationPath: "run.sh")
        try? fm.createSymbolicLink(atPath: src.appendingPathComponent("out").path, withDestinationPath: "/etc/hosts")
        // (fine by itself, until it comes into a folder that has a link named "own")
        try? fm.createSymbolicLink(atPath: src.appendingPathComponent("via").path, withDestinationPath: "../own/hosts")
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/zip")
        p.arguments = ["-qry", zip.path, "packed"]
        p.currentDirectoryURL = root
        try? p.run()
        p.waitUntilExit()
        // (kept for the rest of the tests: the app's own would put a message over the window)
        let told = LeftOutTold()
        setLeftOutListener(listener: told)
        _ = try? Archive.open(path: zip.path, password: nil).extractAll(dest: out.path)
        check(told.lines == ["packed.zip 1"], "the app is told of a link that an extraction left out")
        let made = out.appendingPathComponent("packed")
        func leads(_ name: String) -> String? { try? fm.destinationOfSymbolicLink(atPath: made.appendingPathComponent(name).path) }
        check(leads("in") == "run.sh" && leads("out") == nil, "a link in an archive is made, one that leads outside is left out")
        check(fm.isExecutableFile(atPath: made.appendingPathComponent("run.sh").path), "a script out of an archive can still be run")
        // a downloaded archive, and a drag of one file out of it
        let mark = "0081;00000000;Safari;", dragged = root.appendingPathComponent("dragged.sh")
        setxattr(zip.path, "com.apple.quarantine", mark, mark.utf8.count, 0, 0)
        guard let arc = try? Archive.open(path: zip.path, password: nil) else {
            check(false, "a downloaded archive opens")
            return done()
        }
        let promise = ArchiveDrag.provider(arc, inner: "packed/run.sh", isDir: false)
        ArchivePromises.shared.filePromiseProvider(promise, writePromiseTo: dragged) { _ in }
        check(fm.isExecutableFile(atPath: dragged.path) && getxattr(dragged.path, "com.apple.quarantine", nil, 0, 0, 0) == mark.utf8.count,
              "a script dragged out of a downloaded archive is marked as a download too")
        // into folders with a link of the user's: dragged to another app, and pasted or dropped in this one
        let finder = root.appendingPathComponent("finder"), here = root.appendingPathComponent("here"), scratch = ArchiveStore.scratchFolder()
        for d in [finder, here] {
            try? fm.createDirectory(at: d, withIntermediateDirectories: true)
            try? fm.createSymbolicLink(atPath: d.appendingPathComponent("own").path, withDestinationPath: "/etc")
        }
        func isRight(_ d: URL) -> Bool {
            func leads(_ name: String) -> String? { try? fm.destinationOfSymbolicLink(atPath: d.appendingPathComponent(name).path) }
            return leads("own") == "/etc" && leads("packed/in") == "run.sh" && leads("packed/via") == nil
        }
        check(leads("via") == "../own/hosts", "a link to something that is not there is made")
        ArchivePromises.shared.filePromiseProvider(ArchiveDrag.provider(arc, inner: "packed", isDir: true), writePromiseTo: finder.appendingPathComponent("packed")) { _ in }
        check(isRight(finder), "a folder dragged out of an archive does not lead out through a link that was there")
        _ = try? arc.extract(innerPaths: ["packed"], dest: scratch.path)
        Transfer(.copy, [scratch.appendingPathComponent("packed")], into: here).start(window: nil) { _ in
            check(isRight(here), "a folder pasted out of an archive does not lead out through a link that was there")
            undoAcross(root, then: done)
        }
    }

    /// 13b'. undoing a move from another disk copies, so it does not run on the main thread: it has a card and Stop, and a Stop
    /// leaves the item whole in one place.
    private static func undoAcross(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default, um = FileUndo.shared.manager
        let image = root.appendingPathComponent("across.dmg"), volume = root.appendingPathComponent("across")
        guard hdiutil(["create", "-size", "300m", "-fs", "ExFAT", "-volname", "RFACROSS", image.path]),
              hdiutil(["attach", "-nobrowse", "-mountpoint", volume.path, image.path]) else {
            check(false, "a test disk image mounts")
            return done()
        }
        let dir = root.appendingPathComponent("across-from"), big = dir.appendingPathComponent("big.bin"), there = volume.appendingPathComponent("big.bin")
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        let size = 200_000_000
        try? Data(repeating: 7, count: size).write(to: big)
        func bytes(_ u: URL) -> Int { ((try? fm.attributesOfItem(atPath: u.path))?[.size] as? Int) ?? -1 }
        func until(_ ready: () -> Bool) async {
            let end = Date().addingTimeInterval(20)
            while !ready(), Date() < end { try? await Task.sleep(for: .milliseconds(20)) }
        }
        um.removeAllActions()
        var moved = false
        Transfer(.move, [big], into: volume).start(window: nil) { _ in moved = true }
        Task { @MainActor in
            await until { moved }
            check(bytes(big) == -1 && bytes(there) == size, "a big file moves to another disk")
            um.undo()
            let card = StatusCenter.shared.cards.first
            check(FileUndo.shared.running == 1 && bytes(there) == size, "an undo that goes to another disk does not hold up the window")
            await until { StatusCenter.shared.cards.first !== card || FileUndo.shared.running == 0 }
            let mine = StatusCenter.shared.cards.first
            check(mine !== card && mine?.title.contains(um.redoActionName) == true, "it has a card (\(mine?.title ?? "none"))")
            mine?.cancel?()
            await until { FileUndo.shared.running == 0 }
            check([bytes(big), bytes(there)].sorted() == [-1, size], "stopped, it leaves the file whole in one place (\(bytes(big)), \(bytes(there)))")
            // (a Stop that came too late: the file is back already)
            if bytes(big) == -1 {
                um.removeAllActions()
                FileUndo.shared.record(.moves([(from: there, to: big)]), title: "Move")
                um.undo()
            }
            // asked for before the undo is through: it runs then
            um.redo()
            await until { FileUndo.shared.running == 0 && bytes(there) == size }
            check(bytes(big) == -1 && bytes(there) == size, "a redo waits for the undo, and moves it again")
            await until { FileUndo.shared.running == 0 }
            um.undo()
            await until { FileUndo.shared.running == 0 }
            check(bytes(big) == size && bytes(there) == -1, "undone to its end, the file is back on its disk")
            // two steps, the second one needs the first: asked for while the undo still copies, they keep their order
            um.redo()
            await until { FileUndo.shared.running == 0 }
            let named = volume.appendingPathComponent("named.bin")
            try? fm.moveItem(at: there, to: named)
            FileUndo.shared.record(.moves([(from: named, to: there)]), title: "Rename")
            for _ in 1...2 { um.undo() }
            for _ in 1...2 { um.redo() }
            await until { FileUndo.shared.running == 0 }
            check([big, there, named].map(bytes) == [-1, -1, size], "redos asked for while an undo runs are done after it, in their order")
            um.removeAllActions()
            _ = hdiutil(["detach", "-force", volume.path])
            ejectSelected(root, then: done)
        }
    }

    /// ⌘E ejects the disk selected in the list, not only the one the folder shown is on.
    private static func ejectSelected(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("eject"), volume = dir.appendingPathComponent("disk"), image = root.appendingPathComponent("eject.dmg")
        try? FileManager.default.createDirectory(at: volume, withIntermediateDirectories: true)
        guard hdiutil(["create", "-size", "8m", "-fs", "ExFAT", "-volname", "RFEJECT", image.path]),
              hdiutil(["attach", "-nobrowse", "-mountpoint", volume.path, image.path]) else {
            check(false, "a test disk image mounts")
            return done()
        }
        let wc = AppDelegate.shared.openWindow(at: dir)
        func later(_ next: @escaping @MainActor () -> Void) { DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { MainActor.assumeIsolated(next) } }
        later {
            check(wc.ejectableVolume() == nil, "a folder on the startup disk has nothing to eject")
            wc.list.selectAllItems()
            check(wc.ejectableVolume()?.lastPathComponent == "disk", "⌘E ejects the disk selected (got \(wc.ejectableVolume()?.path ?? "-"))")
            wc.navigate(to: volume)
            later {
                check(wc.ejectableVolume()?.lastPathComponent == "disk", "⌘E ejects the disk of the folder shown")
                wc.close()
                // (the window's watch lets go of the disk first)
                later {
                    _ = hdiutil(["detach", volume.path])
                    done()
                }
            }
        }
    }

    /// 14. a folder can't be put inside itself by another spelling of the way in (issue 759):
    /// through a link to its own subfolder, or in other letter case on a disk that ignores it.
    private static func inside(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default
        let box = root.appendingPathComponent("Box"), sub = box.appendingPathComponent("sub")
        let link = root.appendingPathComponent("to-sub"), other = root.appendingPathComponent("box/sub")
        try? fm.createDirectory(at: sub, withIntermediateDirectories: true)
        fm.createFile(atPath: box.appendingPathComponent("f.txt").path, contents: Data("f".utf8))
        try? fm.createSymbolicLink(at: link, withDestinationURL: sub)
        let caseless = fm.fileExists(atPath: other.path)
        var done1 = false, done2 = false
        Transfer(.copy, [box], into: link).start(window: nil) { _ in done1 = true }
        if caseless { Transfer(.copy, [box], into: other).start(window: nil) { _ in done2 = true } }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
            check(!done1 && !fm.fileExists(atPath: sub.appendingPathComponent("Box").path),
                  "a copy into a link to its own subfolder is refused")
            if caseless {
                check(!done2 && !fm.fileExists(atPath: sub.appendingPathComponent("Box").path),
                      "a copy into its own subfolder in other letter case is refused")
            }
            check((try? FileOps.paste([box], into: link, move: false)) == nil
                  && !fm.fileExists(atPath: sub.appendingPathComponent("Box").path),
                  "a paste into a link to its own subfolder is refused")
            if caseless {
                check((try? FileOps.paste([box], into: other, move: false)) == nil
                      && !fm.fileExists(atPath: sub.appendingPathComponent("Box").path),
                      "a paste into its own subfolder in other letter case is refused")
            }
            let toBox = root.appendingPathComponent("to-box")
            try? fm.createSymbolicLink(at: toBox, withDestinationURL: box)
            let pasted = (try? FileOps.paste([toBox], into: sub, move: false))?.first
            check(pasted.flatMap { try? fm.destinationOfSymbolicLink(atPath: $0.path) } != nil,
                  "a link to a folder pastes into that folder as a link")
            // the same two ways in on exFAT, a disk without APFS's file identities of its own
            let image = root.appendingPathComponent("inside.dmg"), volume = root.appendingPathComponent("inside")
            guard hdiutil(["create", "-size", "8m", "-fs", "ExFAT", "-volname", "RFTEST3", image.path]),
                  hdiutil(["attach", "-nobrowse", "-mountpoint", volume.path, image.path]) else {
                check(false, "a test exFAT image mounts")
                return done()
            }
            let xbox = volume.appendingPathComponent("Box"), xsub = xbox.appendingPathComponent("sub")
            let xlink = volume.appendingPathComponent("to-sub")
            try? fm.createDirectory(at: xsub, withIntermediateDirectories: true)
            fm.createFile(atPath: xbox.appendingPathComponent("f.txt").path, contents: Data("f".utf8))
            try? fm.createSymbolicLink(at: xlink, withDestinationURL: xsub)
            var xdone1 = false, xdone2 = false
            Transfer(.copy, [xbox], into: xlink).start(window: nil) { _ in xdone1 = true }
            Transfer(.copy, [xbox], into: volume.appendingPathComponent("box/sub")).start(window: nil) { _ in xdone2 = true }
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
                check(!xdone1 && !xdone2 && !fm.fileExists(atPath: xsub.appendingPathComponent("Box").path),
                      "on exFAT a copy into its own subfolder by a link or other letter case is refused")
                let vol = try? volume.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey, .volumeAvailableCapacityKey])
                check(vol.map { HomeView.freeBytes($0) > 0 } ?? false, "an exFAT disk's free space is not 0 (issue 758)")
                let space = HomeView.spaceText(of: volume)
                check(!space.isEmpty && space != HomeView.spaceText(of: URL(fileURLWithPath: NSHomeDirectory())),
                      "the status bar's free space is that of the disk the folder is on (issue 6074)")
                _ = hdiutil(["detach", volume.path])
                done()
            }
        }
    }

    /// 15. moving a file between the two panes updates both panes at once (issue 1357):
    /// dragging from the active or inactive pane, moving to the other pane, and undoing a move.
    private static func dualPaneMove(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default
        let leftDir = root.appendingPathComponent("pane-left")
        let rightDir = root.appendingPathComponent("pane-right")
        try? fm.createDirectory(at: leftDir, withIntermediateDirectories: true)
        try? fm.createDirectory(at: rightDir, withIntermediateDirectories: true)
        let first = leftDir.appendingPathComponent("first.txt")
        let second = leftDir.appendingPathComponent("second.txt")
        fm.createFile(atPath: first.path, contents: Data("1".utf8))
        fm.createFile(atPath: second.path, contents: Data("2".utf8))

        // a new tab stands beside the current one, or last (issue 6078)
        let besideWas = UserDefaults.standard.object(forKey: "newTabsBeside")
        for beside in [true, false] {
            AppSettings.newTabsBeside = beside
            let w = BrowserWindowController(url: root)
            w.restore([root.path, leftDir.path], active: 0)
            w.openTab(rightDir)
            let names = w.tabAddresses.map { ($0 as NSString).lastPathComponent }
            check(names.firstIndex(of: "pane-right") == (beside ? 1 : 2) && w.activeTab == (beside ? 1 : 2),
                  beside ? "a new tab opens beside the current one" : "a new tab opens at the end of the tabs")
            w.close()
        }
        if let besideWas { UserDefaults.standard.set(besideWas, forKey: "newTabsBeside") } else { UserDefaults.standard.removeObject(forKey: "newTabsBeside") }

        // over the tabs the window stays put, or a dragged tab takes it along (issue 6073)
        do {
            let w = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 800, height: 40), styleMask: [.titled], backing: .buffered, defer: false)
            w.isReleasedWhenClosed = false
            let strip = TabStripView(frame: NSRect(x: 0, y: 0, width: 800, height: 40))
            w.contentView = strip
            func moves(over x: CGFloat, tabs n: Int) -> Bool {
                strip.tabs = Array(repeating: TabInfo(title: "tab", icon: "folder"), count: n)
                strip.layoutSubtreeIfNeeded()
                strip.holdWindow(pointer: NSPoint(x: x, y: strip.bounds.midY))
                return w.isMovable
            }
            check(!moves(over: 30, tabs: 2), "the window stays put under a dragged tab")
            check(moves(over: strip.usedWidth + 40, tabs: 2), "the empty part of the tab strip moves the window")
            check(moves(over: 30, tabs: 1), "a window's only tab moves the window")
        }

        // with "Open new tabs in dual pane" the first tab, a later one and restored ones are split
        // (issue 5621); Settings is not
        let newTabsWere = AppSettings.dualPaneNewTabs
        AppSettings.dualPaneNewTabs = true
        let split = BrowserWindowController(url: leftDir)
        split.openTab(rightDir)
        split.openTab(BrowserTab.settingsURL, activate: false)
        func splitTabs() -> [Bool] { (split.scriptState()["tabs"] as? [[String: Any]] ?? []).map { $0["other_path"] != nil } }
        check(splitTabs() == [true, true, false], "new tabs open in dual pane, Settings in one")
        split.restore([leftDir.path, rightDir.path], active: 0)
        check(splitTabs() == [true, true], "restored tabs open in dual pane")
        split.close()
        AppSettings.dualPaneNewTabs = newTabsWere

        let wc = BrowserWindowController(url: leftDir)
        wc.toggleDualPane(nil)
        wc.navigate(to: rightDir)

        func waitUntil(timeout: TimeInterval = 5, _ ready: @escaping () -> Bool, then next: @escaping (Bool) -> Void) {
            let deadline = Date().addingTimeInterval(timeout)
            func poll() {
                if ready() { return next(true) }
                if Date() >= deadline { return next(false) }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { MainActor.assumeIsolated { poll() } }
            }
            poll()
        }

        waitUntil({ wc.leftList.folder?.rowOf(name: "first.txt") != nil && wc.rightList.url == rightDir.standardizedFileURL && wc.rightList.folder != nil }) { ok in
            check(ok && wc.rightList.folder?.rowOf(name: "first.txt") == nil,
                  "dual pane starts with files listed in the left pane only")
            // 15a. drag from active left pane to inactive right pane
            wc.leftList.onFocus?()
            wc.rightList.transfer([first], into: rightDir, kind: .move, selectHere: true)
            waitUntil({ wc.leftList.folder?.rowOf(name: "first.txt") == nil && wc.rightList.folder?.rowOf(name: "first.txt") != nil }) { ok in
                check(ok, "moving from the active left pane to the right pane removes it from the left pane at once")
                // 15b. drag from now-inactive left pane to active right pane
                wc.rightList.transfer([second], into: rightDir, kind: .move, selectHere: true)
                waitUntil({ wc.leftList.folder?.rowOf(name: "second.txt") == nil && wc.rightList.folder?.rowOf(name: "second.txt") != nil }) { ok in
                    check(ok, "moving from the inactive left pane to the active right pane removes it from the left pane at once")
                    // 15c. Move to Other Pane (⇧F6) from right pane back to inactive left pane
                    wc.moveToOtherPane(nil)
                    waitUntil({ wc.rightList.folder?.rowOf(name: "second.txt") == nil && wc.leftList.folder?.rowOf(name: "second.txt") != nil }) { ok in
                        check(ok, "Move to Other Pane updates both the source and destination panes")
                        // 15d. Undo (⌘Z) brings it back to the right pane and removes it from the left pane
                        FileUndo.shared.manager.undo()
                        waitUntil({ wc.leftList.folder?.rowOf(name: "second.txt") == nil && wc.rightList.folder?.rowOf(name: "second.txt") != nil }) { ok in
                            check(ok, "undoing a dual-pane move updates both panes")
                            wc.close()
                            done()
                        }
                    }
                }
            }
        }
    }

    /// A folder the app had no access to shows its files when the app comes to the front and may
    /// read it now (the Trash, once Full Disk Access is on), and is left alone while it may not.
    private static func reopenedFolder(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default
        let dir = root.appendingPathComponent("no-access")
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        fm.createFile(atPath: dir.appendingPathComponent("a.txt").path, contents: Data("a".utf8))
        try? fm.setAttributes([.posixPermissions: 0o000], ofItemAtPath: dir.path)
        let wc = BrowserWindowController(url: dir)
        func after(_ s: TimeInterval, _ next: @escaping @MainActor () -> Void) {
            DispatchQueue.main.asyncAfter(deadline: .now() + s) { MainActor.assumeIsolated { next() } }
        }
        func comeToFront() { NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: NSApp) }
        after(1) {
            comeToFront()
            after(1) {
                check(wc.list.displayedFolder == nil, "a folder without access stays closed when the app comes to the front")
                try? fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: dir.path)
                comeToFront()
                after(1) {
                    check(wc.list.displayedFolder?.rowOf(name: "a.txt") != nil, "a folder that got access shows its files when the app comes to the front")
                    wc.close()
                    sharedSort(root, then: done)
                }
            }
        }
    }

    /// With "Remember the sort order" on, a sort chosen in one pane shows in the other one at once.
    private static func sharedSort(_ root: URL, then done: @escaping () -> Void) {
        let dirs = ["sort-one", "sort-two"].map { root.appendingPathComponent($0) }
        for d in dirs {
            try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true)
            for f in ["a.txt", "b.txt"] { FileManager.default.createFile(atPath: d.appendingPathComponent(f).path, contents: Data("1".utf8)) }
        }
        let d = UserDefaults.standard, keys = ["rememberSort", "sortScope", "syncLayout", "folderSorts", "sortKey", "descending"], was = keys.map { d.object(forKey: $0) }
        let grouped = withoutGroups()
        for k in keys { d.removeObject(forKey: k) }
        let wc = BrowserWindowController(url: dirs[0])
        wc.toggleDualPane(nil)
        wc.navigate(to: dirs[0])
        let left = wc.leftList, right = wc.rightList
        func firsts() -> [String?] { [left, right].map { $0.folder?.item(row: 0)?.name } }
        func later(_ next: @escaping @MainActor () -> Void) { DispatchQueue.main.asyncAfter(deadline: .now() + 1) { MainActor.assumeIsolated(next) } }
        later {
            left.sort(by: .name, ascending: false)
            check(firsts() == ["b.txt", "a.txt"], "a sort that is not remembered stays in its pane (got \(firsts()))")
            left.sort(by: .name, ascending: true)
            d.set(true, forKey: "rememberSort")
            left.sort(by: .name, ascending: false)
            check(firsts() == ["b.txt", "b.txt"] && !right.ascending, "a sort remembered for the folder shows in both panes (got \(firsts()))")
            right.sort(by: .name, ascending: true)
            check(firsts() == ["a.txt", "a.txt"] && left.ascending, "and from the other pane too (got \(firsts()))")
            wc.navigate(to: dirs[1])
            later {
                left.sort(by: .name, ascending: false)
                check(firsts() == ["b.txt", "a.txt"], "a pane with another folder keeps that folder's sort (got \(firsts()))")
                d.set("all", forKey: "sortScope")
                left.sort(by: .name, ascending: false)
                check(firsts() == ["b.txt", "b.txt"], "a sort remembered for every folder shows in a pane with another folder (got \(firsts()))")
                wc.close()
                for (k, v) in zip(keys, was) { if let v { d.set(v, forKey: k) } else { d.removeObject(forKey: k) } }
                grouped()
                done()
            }
        }
    }

    /// 16. a closed window goes from memory with both its panes (issue 1791): closures that
    /// held the window or a pane kept every closed window and its views alive.
    private static func closedWindowFreed(_ root: URL, then done: @escaping () -> Void) {
        final class Weak { weak var window: BrowserWindowController?; weak var left: FileListController?; weak var right: FileListController? }
        let w = Weak()
        do {
            let wc = AppDelegate.shared.openWindow(at: root)
            wc.toggleDualPane(nil)
            wc.openTab(root)
            wc.toggleShelf(nil)
            w.window = wc; w.left = wc.leftList; w.right = wc.rightList
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
            MainActor.assumeIsolated { w.window?.window?.performClose(nil) }
            DispatchQueue.main.asyncAfter(deadline: .now() + 2) {
                MainActor.assumeIsolated {
                    check(w.window == nil, "a closed window goes from memory")
                    check(w.left == nil && w.right == nil, "a closed window's two panes go from memory")
                    archiveWork(root) { staysAwake(then: done) }
                }
            }
        }
    }

    /// 16b. compressing and extracting have a card with Stop.
    private static func archiveWork(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default, um = FileUndo.shared.manager
        let top = root.appendingPathComponent("archive-work"), src = top.appendingPathComponent("src"), out = top.appendingPathComponent("out")
        for (path, text) in [("src/a.txt", "a"), ("src/sub/b.txt", "b"), ("out/src/a.txt", "mine")] {
            let u = top.appendingPathComponent(path)
            try? fm.createDirectory(at: u.deletingLastPathComponent(), withIntermediateDirectories: true)
            fm.createFile(atPath: u.path, contents: Data(text.utf8))
        }
        func names(_ dir: URL) -> [String] { ((fm.enumerator(atPath: dir.path)?.allObjects as? [String]) ?? []).sorted() }
        func until(_ ready: () -> Bool) async {
            let end = Date().addingTimeInterval(20)
            while !ready(), Date() < end { try? await Task.sleep(for: .milliseconds(50)) }
        }
        Task { @MainActor in
            um.removeAllActions()
            let zip = top.appendingPathComponent("x.zip")
            var made: URL?, said: String?, shown: [String]?
            ArchiveWork.compress([src], to: zip, format: .zip, done: { made = $0 }, failed: { said = $0 })
            var card = StatusCenter.shared.cards.first
            check(card?.title.contains("src") == true && card?.state == .running, "compressing has a card (\(card?.title ?? "none"))")
            await until { card?.state != .running }
            check(made?.path == zip.path && fm.fileExists(atPath: zip.path) && card?.state == .done, "and makes the archive (\(said ?? "ok"))")
            ArchiveWork.extract([zip, zip], into: out, { _ in (out.path, "x") }, done: { shown = $0 }, failed: { said = $0 })
            card = StatusCenter.shared.cards.first
            check(card?.title.contains("x.zip") == true && card?.state == .running, "extracting has a card (\(card?.title ?? "none"))")
            await until { card?.state != .running }
            check(card?.state == .done && shown?.count == 2
                    && names(out) == ["src", "src/a (2).txt", "src/a (3).txt", "src/a.txt", "src/sub", "src/sub/b (2).txt", "src/sub/b.txt"],
                  "and puts out both archives, nothing over what is there (\(names(out)))")
            um.undo()
            check(!fm.fileExists(atPath: zip.path), "undoing Compress takes the archive away")
            um.removeAllActions()
            var noise = Data(count: 60_000_000)
            noise.withUnsafeMutableBytes { arc4random_buf($0.baseAddress!, $0.count) }
            try? noise.write(to: top.appendingPathComponent("noise.bin"))
            made = nil
            ArchiveWork.compress([top.appendingPathComponent("noise.bin")], to: top.appendingPathComponent("slow.7z"), format: .sevenZ, level: 9,
                                 done: { made = $0 }, failed: { said = $0 })
            card = StatusCenter.shared.cards.first
            await until { (card?.done ?? 0) > 0 }
            check((card?.total ?? 0) >= 60_000_000, "the card shows how far it is (\(card?.done ?? 0) of \(card?.total ?? 0))")
            card?.cancel?()
            await until { card?.state != .running }
            check(card?.state == .cancelled && made == nil && said == nil, "Stop ends it, with no error (\(said ?? "none"))")
            let left = names(top).filter { $0.contains("slow") }
            check(left.isEmpty && !um.canUndo, "and leaves nothing (\(left))")
            ArchiveWork.extract([top.appendingPathComponent("noise.bin")], into: out, { _ in (out.path, "x") }, done: { _ in }, failed: { said = $0 })
            card = StatusCenter.shared.cards.first
            await until { card?.state != .running }
            var failed = false
            if case .failed = card?.state { failed = true }
            check(failed && said != nil, "an archive that can't be read says so (\(said ?? "none"))")
            StatusCenter.shared.clearFinished()
            done()
        }
    }

    /// The Mac is kept from idle sleep while an operation works, and only then (asked of macOS, not of the app).
    private static func staysAwake(then done: @escaping () -> Void) {
        func held() -> Bool {
            var all: Unmanaged<CFDictionary>?
            guard IOPMCopyAssertionsByProcess(&all) == kIOReturnSuccess, let byProcess = all?.takeRetainedValue() as? [NSNumber: [[String: Any]]] else { return false }
            return (byProcess[NSNumber(value: getpid())] ?? []).contains { ($0["AssertName"] as? String)?.contains("rustyfiles is working") == true }
        }
        func becomes(_ on: Bool) async -> Bool {
            let end = Date().addingTimeInterval(3)
            while held() != on, Date() < end { try? await Task.sleep(for: .milliseconds(50)) }
            return held() == on
        }
        Task { @MainActor in
            let card = StatusCenter.shared.add(title: "awake", folder: nil, cancel: nil)
            card.pause = { _ in }
            try? await Task.sleep(for: .milliseconds(300))
            check(!held(), "an operation with nothing measured yet lets the Mac sleep")
            card.update(done: 1, total: 10)
            var ok = await becomes(true)
            check(ok, "one that works keeps the Mac awake")
            card.setPaused(true)
            ok = await becomes(false)
            check(ok, "a paused one lets it sleep")
            card.setPaused(false)
            ok = await becomes(true)
            check(ok, "resumed it keeps it awake again")
            // what the add-on says of a download, as its loop passes it on
            for (what, status) in [("paused in the add-on", ["status": "paused"]),
                                   ("that has finished and only seeds", ["status": "active", "hdSeeding": true])] as [(String, [String: Any])] {
                card.setResting(HyperDownload.rests(status))
                let slept = await becomes(false)
                card.setResting(HyperDownload.rests(["status": "active", "hdSeeding": false]))
                let woke = await becomes(true)
                check(slept && woke && !card.isPaused, "a download \(what) lets it sleep, one that goes on does not (\(slept), \(woke))")
            }
            card.succeed()
            ok = await becomes(false)
            check(ok, "one that has ended lets it sleep")
            StatusCenter.shared.clearFinished()
            done()
        }
    }

    /// 17. a right-click in the Name column past the end of a name opens the folder's menu, as
    /// on empty space; on the name itself, the item's menu.
    private static func besideName(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("beside-name")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        FileManager.default.createFile(atPath: dir.appendingPathComponent("a.txt").path, contents: Data("a".utf8))
        let wc = AppDelegate.shared.openWindow(at: dir)
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
            MainActor.assumeIsolated {
                let t = wc.list.table
                @MainActor func menu(atX x: CGFloat) -> [String] {
                    let row = t.rect(ofRow: 0)
                    let p = t.convert(NSPoint(x: x, y: row.midY), to: nil)
                    guard let e = NSEvent.mouseEvent(with: .rightMouseDown, location: p, modifierFlags: [], timestamp: 0, windowNumber: wc.window?.windowNumber ?? 0, context: nil, eventNumber: 0, clickCount: 1, pressure: 1) else { return [] }
                    return t.menu(for: e)?.items.map(\.title) ?? []
                }
                let name = t.tableColumns.firstIndex { $0.identifier.rawValue == ListColumn.name.rawValue } ?? 0
                let col = t.rect(ofColumn: name)
                check(t.numberOfRows == 1 && menu(atX: col.maxX - 10).contains(String(localized: "Disk usage")),
                      "a right-click beside a name opens the folder's menu")
                check(!menu(atX: col.minX + 40).contains(String(localized: "Disk usage")),
                      "a right-click on a name opens the item's menu")
                wc.close()
                tabHistory(root)
                done()
            }
        }
    }

    /// "Continue where you left off" keeps where each tab was before and the tabs closed.
    private static func tabHistory(_ root: URL) {
        let dirs = ["a", "b", "c"].map { root.appendingPathComponent("tab-history").appendingPathComponent($0, isDirectory: true) }
        for d in dirs { try? FileManager.default.createDirectory(at: d, withIntermediateDirectories: true) }
        func name(_ w: BrowserWindowController) -> String { w.current.lastPathComponent }
        let wc = BrowserWindowController(url: dirs[0])
        wc.navigate(to: dirs[1])
        wc.navigate(to: dirs[2])
        wc.goBack(nil)
        wc.openTab(dirs[0], activate: true)
        wc.closeTab(nil)
        let saved = (try? JSONEncoder().encode(wc.session)).flatMap { try? JSONDecoder().decode(Sessions.Window.self, from: $0) }
        wc.close()
        guard let saved else { return check(false, "a session with its history is written and read") }
        let again = BrowserWindowController(url: root)
        again.restore(saved.tabs, active: saved.active, history: saved)
        let opened = name(again)
        again.goBack(nil)
        let before = name(again)
        again.goForward(nil)
        again.goForward(nil)
        check([opened, before, name(again)] == ["b", "a", "c"], "a tab opened again goes Back and Forward to where it was (got \(opened), \(before), \(name(again)))")
        again.reopenClosedTab(nil)
        check(again.tabURLs.count == 2 && again.tabURLs.last?.lastPathComponent == "a", "⇧⌘T brings back a tab closed before the start")
        // the first tab's folder is gone: the second keeps its own history
        let gone = Sessions.Window(tabs: [dirs[0].path + "-gone", dirs[1].path], active: 0, back: [[dirs[0].path], [dirs[2].path]])
        again.restore(gone.tabs, active: 0, history: gone)
        again.goBack(nil)
        check(name(again) == "c", "a tab left out takes its own history with it (got \(name(again)))")
        again.close()
        let old = try? JSONDecoder().decode([Sessions.Window].self, from: Data(#"[{"tabs":["/"],"active":0}]"#.utf8))
        check(old?.first?.tabs == ["/"], "a session written before there was a history still opens")
    }

    /// tags show as dots beside the name while the Tags column is off, at once when given from the
    /// menu (issue 7148)
    private static func tagDots(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("tag-dots")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let files = ["a.txt", "b.txt"].map { dir.appendingPathComponent($0) }
        for f in files { FileManager.default.createFile(atPath: f.path, contents: Data("a".utf8)) }
        let tags = TagStore.all.filter { TagStore.color($0.color) != nil }.prefix(2).map(\.name)
        try? (files[0] as NSURL).setResourceValue(tags, forKey: .tagNamesKey)
        let d = UserDefaults.standard, keys = ["viewMode", "columns"], was = keys.map { d.object(forKey: $0) }
        AppSettings.setShowsColumn(.tags, false)
        let wc = AppDelegate.shared.openWindow(at: dir)
        wc.list.setViewMode(.details)
        // (by name: the window does not always list the two files in this order)
        @MainActor func dots(_ name: String) -> Int? {
            guard let row = wc.list.folder?.rowOf(name: name) else { return nil }
            return (wc.list.table.view(atColumn: 0, row: Int(row), makeIfNecessary: true) as? NameCellView)?.tagDots.count
        }
        func later(_ then: @escaping @MainActor () -> Void) { DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { MainActor.assumeIsolated(then) } }
        later {
            check(tags.count == 2 && dots("a.txt") == 2 && dots("b.txt") == 0, "a file's two tags are two dots beside its name (got \(String(describing: dots("a.txt"))))")
            let b = MenuBuilder()
            MenuActions.tagsMenu([files[1]], b)
            if let i = b.menu.items.firstIndex(where: { $0.title == tags.first }) { b.menu.performActionForItem(at: i) }
            later {
                check(dots("b.txt") == 1 && dots("a.txt") == 2, "a tag given from the menu shows at once (got \(String(describing: dots("b.txt"))))")
                AppSettings.setShowsColumn(.tags, true)
                later {
                    check(dots("a.txt") == 0, "with the Tags column on the names carry no dots")
                    for (k, v) in zip(keys, was) { d.set(v, forKey: k) }
                    wc.close()
                    reloadKeepsFocus(root, then: done)
                }
            }
        }
    }

    /// A change on disk lists the folder again but leaves the keyboard where it is: the address being typed was closed.
    private static func reloadKeepsFocus(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("reload-focus"), fm = FileManager.default
        try? fm.createDirectory(at: dir.appendingPathComponent("sub"), withIntermediateDirectories: true)
        let mixed = dir.appendingPathComponent("mixed")
        try? fm.createDirectory(at: mixed, withIntermediateDirectories: true)
        for n in 0..<4 { fm.createFile(atPath: mixed.appendingPathComponent("\(n).txt").path, contents: Data("1".utf8)) }
        let wc = AppDelegate.shared.openWindow(at: dir)
        func later(_ next: @escaping @MainActor () -> Void) { DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { MainActor.assumeIsolated(next) } }
        later {
            wc.focusAddress(nil)
            let typing = wc.window?.firstResponder is NSTextView
            fm.createFile(atPath: dir.appendingPathComponent("new.txt").path, contents: Data("1".utf8))
            later {
                check(typing && wc.list.folder?.rowOf(name: "new.txt") != nil && wc.window?.firstResponder is NSTextView,
                      "a file that appears in the folder leaves the keyboard in the address box")
                wc.navigate(to: dir.appendingPathComponent("sub"))
                later {
                    check(wc.window?.firstResponder === (wc.list.viewMode.isGrid ? wc.list.tiles : wc.list.table), "a folder gone to takes the keyboard")
                    // Adaptive layout: pictures that arrive turn the rows into tiles, and the table with the keyboard is hidden
                    let d = UserDefaults.standard, keys = ["viewMode", "syncLayout", "adaptiveLayout"]
                    let was = keys.map { d.object(forKey: $0) }
                    AppSettings.syncLayout = true
                    AppSettings.adaptiveLayout = true
                    wc.navigate(to: mixed)
                    later {
                        let rows = wc.list.viewMode == .details && wc.window?.firstResponder === wc.list.table
                        for n in 0..<8 { fm.createFile(atPath: mixed.appendingPathComponent("\(n).jpg").path, contents: Data("1".utf8)) }
                        later {
                            check(rows && wc.list.viewMode == .tiles && wc.window?.firstResponder === wc.list.tiles, "the list keeps the keyboard when a change on disk turns its rows into tiles")
                            for (key, value) in zip(keys, was) { if let value { d.set(value, forKey: key) } else { d.removeObject(forKey: key) } }
                            wc.close()
                            done()
                        }
                    }
                }
            }
        }
    }

    /// 18. a picture replaced in place (Finder's Replace) shows its new thumbnail in Tiles
    /// without leaving the folder (issue 1976): the cache was keyed by path alone.
    private static func replacedPicture(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("replaced-picture")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let file = dir.appendingPathComponent("proof.png")
        func png(_ color: NSColor, side: Int) -> Data {
            let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: side, pixelsHigh: side, bitsPerSample: 8, samplesPerPixel: 4,
                                       hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
            color.setFill()
            NSRect(x: 0, y: 0, width: side, height: side).fill()
            NSGraphicsContext.restoreGraphicsState()
            return rep.representation(using: .png, properties: [:])!
        }
        try? png(.red, side: 64).write(to: file)
        let wc = AppDelegate.shared.openWindow(at: dir)
        // with one layout everywhere Tiles become the default view: put the setting back after
        let d = UserDefaults.standard, was = d.object(forKey: "viewMode")
        wc.list.setViewMode(.tiles)
        if let was { d.set(was, forKey: "viewMode") } else { d.removeObject(forKey: "viewMode") }
        @MainActor func blueness() -> CGFloat? {
            guard let item = wc.list.tiles.item(at: IndexPath(item: 0, section: 0)) as? TileItem, item.tile.isThumbnail,
                  let cg = item.tile.picture.image?.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return nil }
            let c = NSBitmapImageRep(cgImage: cg).colorAt(x: cg.width / 2, y: cg.height / 2)?.usingColorSpace(.deviceRGB)
            return c.map { $0.blueComponent - $0.redComponent }
        }
        func waitUntil(_ ready: @escaping () -> Bool, then next: @escaping (Bool) -> Void) {
            let deadline = Date().addingTimeInterval(6)
            func poll() {
                if ready() { return next(true) }
                if Date() >= deadline { return next(false) }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { MainActor.assumeIsolated { poll() } }
            }
            poll()
        }
        waitUntil({ (blueness() ?? 0) < -0.5 }) { red in
            check(red, "Tiles show a picture's thumbnail")
            try? png(.blue, side: 96).write(to: file, options: .atomic)
            waitUntil({ (blueness() ?? 0) > 0.5 }) { blue in
                check(blue, "a picture replaced in place shows its new thumbnail (issue 1976)")
                wc.close()
                emptyTrash(root, then: done)
            }
        }
    }

    /// 18b. Empty Trash from the menu bar and the sidebar (on a folder of the test's own, never the real Trash).
    private static func emptyTrash(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default, trash = root.appendingPathComponent("trash"), shut = trash.appendingPathComponent("shut")
        let item = MainMenu.make(install: false).items.compactMap(\.submenu).flatMap(\.items).first { $0.action == #selector(AppDelegate.emptyTrash(_:)) }
        check(item?.keyEquivalentModifierMask == [.command, .shift] && item?.keyEquivalent == MenuBuilder.backspace, "Empty Trash is in the menu bar (⇧⌘⌫)")
        let wc = AppDelegate.shared.openWindow(at: root)
        func sidebarMenu() -> [String] {
            func lists(_ v: NSView) -> [SidebarListView] { (v as? SidebarListView).map { [$0] } ?? v.subviews.flatMap(lists) }
            for list in wc.window?.contentView.map(lists) ?? [] {
                for y in stride(from: 4, to: list.bounds.height, by: 8) {
                    guard let e = NSEvent.mouseEvent(with: .rightMouseDown, location: list.convert(NSPoint(x: 40, y: y), to: nil), modifierFlags: [], timestamp: 0,
                                                     windowNumber: wc.window?.windowNumber ?? 0, context: nil, eventNumber: 0, clickCount: 1, pressure: 1),
                          let titles = list.menu(for: e)?.items.map(\.title), titles.contains(String(localized: "Empty Trash…")) else { continue }
                    return titles
                }
            }
            return []
        }
        func names() -> [String] { ((try? fm.contentsOfDirectory(atPath: trash.path)) ?? []).sorted() }
        func until(_ seconds: Double = 5, _ ready: () -> Bool) async {
            let end = Date().addingTimeInterval(seconds)
            while !ready(), Date() < end { try? await Task.sleep(for: .milliseconds(50)) }
        }
        try? fm.createDirectory(at: shut, withIntermediateDirectories: true)
        for f in ["a.txt", "b.txt", "shut/c.txt"] { fm.createFile(atPath: trash.appendingPathComponent(f).path, contents: Data("x".utf8)) }
        Task { @MainActor in
            await until { !sidebarMenu().isEmpty }
            let titles = sidebarMenu()
            check(titles.contains(String(localized: "Open in new tab")), "a right-click on the sidebar's Trash offers Empty Trash (\(titles))")
            wc.close()
            var ended = false, why: String?
            TrashBin.empty(trash, window: nil, answer: false) { ended = true }
            await until(0.5) { ended }
            check(!ended && names() == ["a.txt", "b.txt", "shut"], "Cancel deletes nothing (\(names()))")
            chmod(shut.path, 0o555)
            TrashBin.empty(trash, window: nil, answer: true, failed: { why = $0 }) { ended = true }
            await until { ended }
            check(ended && why != nil && names().contains("shut"), "an item that can't be deleted says why (\(why ?? "nothing"))")
            chmod(shut.path, 0o755)
            (ended, why) = (false, nil)
            TrashBin.empty(trash, window: nil, answer: true, failed: { why = $0 }) { ended = true }
            await until { ended }
            check(ended && why == nil && names().isEmpty, "Empty Trash deletes everything in it (\(names()))")
            done()
        }
    }

    /// 19. a Finder alias of a folder opens that folder here, not in Finder (issue 2344): an alias is
    /// a file of its own, so it was handed to NSWorkspace like any document.
    private static func folderAlias(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("folder-alias")
        let target = dir.appendingPathComponent("target")
        try? FileManager.default.createDirectory(at: target, withIntermediateDirectories: true)
        guard let alias = try? FileOps.makeAlias(target, in: dir) else {
            check(false, "an alias of a folder can be made")
            return done()
        }
        check(FinderAlias.folder(alias)?.standardizedFileURL == target.standardizedFileURL && FinderAlias.folder(target) == nil,
              "a folder's alias resolves to the folder, the folder itself is no alias")
        let link = dir.appendingPathComponent("link")
        try? FileManager.default.createSymbolicLink(at: link, withDestinationURL: target)
        check(FinderAlias.original(alias)?.standardizedFileURL == target.standardizedFileURL
              && FinderAlias.original(link)?.standardizedFileURL == target.standardizedFileURL
              && FinderAlias.original(target) == nil,
              "an alias and a link have an original to show, a plain folder has none (issue 3774)")
        let wc = AppDelegate.shared.openWindow(at: dir)
        let d = UserDefaults.standard, was = d.object(forKey: "viewMode")
        wc.list.setViewMode(.details)
        if let was { d.set(was, forKey: "viewMode") } else { d.removeObject(forKey: "viewMode") }
        // the user's own settings are used: put this one back as it was
        let newTab = d.object(forKey: "foldersInNewTab")
        AppSettings.foldersInNewTab = false
        func waitUntil(_ ready: @escaping () -> Bool, then next: @escaping (Bool) -> Void) {
            let deadline = Date().addingTimeInterval(6)
            func poll() {
                if ready() { return next(true) }
                if Date() >= deadline { return next(false) }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { MainActor.assumeIsolated { poll() } }
            }
            poll()
        }
        waitUntil({ wc.list.folder?.rowOf(name: alias.lastPathComponent) != nil }) { listed in
            if listed, let row = wc.list.folder?.rowOf(name: alias.lastPathComponent) {
                wc.list.table.selectRowIndexes(IndexSet(integer: Int(row)), byExtendingSelection: false)
                wc.list.openSelected()
            }
            waitUntil({ wc.list.url?.standardizedFileURL == target.standardizedFileURL }) { opened in
                check(listed && opened, "opening a folder's alias opens the folder here (issue 2344)")
                if let newTab { d.set(newTab, forKey: "foldersInNewTab") } else { d.removeObject(forKey: "foldersInNewTab") }
                wc.close()
                done()
            }
        }
    }

    /// 20. a folder given an icon of its own in Finder shows it, a plain folder the plain icon (issue 2343).
    private static func ownFolderIcon(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("own-icon")
        let fm = FileManager.default
        for name in ["custom", "plain"] { try? fm.createDirectory(at: dir.appendingPathComponent(name), withIntermediateDirectories: true) }
        let custom = dir.appendingPathComponent("custom").path, plain = dir.appendingPathComponent("plain").path
        let picture = NSImage(size: NSSize(width: 64, height: 64), flipped: false) { r in NSColor.systemPink.setFill(); r.fill(); return true }
        let set = NSWorkspace.shared.setIcon(picture, forFile: custom, options: [])
        check(set && ItemDisplay.hasOwnIcon(custom) && !ItemDisplay.hasOwnIcon(plain),
              "a folder's own Finder icon is seen, a plain folder has none")
        let developer = fm.homeDirectoryForCurrentUser.appendingPathComponent("Developer")
        check(ItemDisplay.hasOwnIcon(developer.path) && !ItemDisplay.hasOwnIcon(dir.appendingPathComponent("Developer").path)
                && SidebarView.placeIcon(developer) == "place-developer",
              "the home folder's Developer shows its system icon, a Developer elsewhere the plain one (issue 7164)")
        if let f = try? Folder.open(path: dir.path, column: .name, ascending: true, foldersFirst: true, showHidden: false),
           let ci = f.rowOf(name: "custom").flatMap({ f.item(row: $0) }), let pi = f.rowOf(name: "plain").flatMap({ f.item(row: $0) }) {
            let display = ItemDisplay()
            let a = display.icon(ci, path: custom), b = display.icon(pi, path: plain), c = display.icon(pi, path: plain)
            check(a !== b && b === c, "a folder with its own icon shows it in the list (issue 2343)")
        } else {
            check(false, "a folder with its own icon shows it in the list (issue 2343)")
        }
        done()
    }

    /// 20b. symbolic links carry a bottom-left badge without mutating cached base icons (issue 5449).
    private static func symlinkBadge(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default
        let dir = root.appendingPathComponent("symlink-badge")
        let realFile = dir.appendingPathComponent("real.txt")
        let realDir = dir.appendingPathComponent("real-dir")
        let fileLink = dir.appendingPathComponent("file-link.txt")
        let dirLink = dir.appendingPathComponent("dir-link")
        let brokenLink = dir.appendingPathComponent("broken-link.txt")
        try? fm.createDirectory(at: realDir, withIntermediateDirectories: true)
        fm.createFile(atPath: realFile.path, contents: Data("x".utf8))
        func ln(_ target: String, _ link: String) -> Bool {
            let p = Process()
            p.executableURL = URL(fileURLWithPath: "/bin/ln")
            p.arguments = ["-s", target, link]
            p.standardOutput = FileHandle.nullDevice
            p.standardError = FileHandle.nullDevice
            guard (try? p.run()) != nil else { return false }
            p.waitUntilExit()
            return p.terminationStatus == 0
        }
        guard ln("real.txt", fileLink.path),
              ln("real-dir", dirLink.path),
              ln("/nonexistent-rf-5449-target", brokenLink.path),
              let f = try? Folder.open(path: dir.path, column: .name, ascending: true, foldersFirst: true, showHidden: false)
        else {
            check(false, "symlink badge fixture creates symlinks and opens folder (issue 5449)")
            return done()
        }
        func entry(_ name: String) -> FileItem? { f.rowOf(name: name).flatMap { f.item(row: $0) } }
        guard let fi = entry("real.txt"), let di = entry("real-dir"),
              let fl = entry("file-link.txt"), let dl = entry("dir-link"), let bl = entry("broken-link.txt")
        else {
            check(false, "symlink badge fixture lists all items (issue 5449)")
            return done()
        }
        check(!fi.link && !di.link && fl.link && dl.link && bl.link,
              "Folder reports link == true only for file, directory and broken symlinks (issue 5449)")
        func render(_ image: NSImage, side: Int = 64) -> NSBitmapImageRep {
            let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: side, pixelsHigh: side, bitsPerSample: 8, samplesPerPixel: 4,
                                       hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
            NSGraphicsContext.saveGraphicsState()
            NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
            image.draw(in: NSRect(x: 0, y: 0, width: side, height: side), from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: false, hints: nil)
            NSGraphicsContext.restoreGraphicsState()
            return rep
        }
        func diffPixels(_ a: NSBitmapImageRep, _ b: NSBitmapImageRep, x: Range<Int>, y: Range<Int>) -> Int {
            var count = 0
            for py in y {
                for px in x {
                    guard let ca = a.colorAt(x: px, y: py)?.usingColorSpace(.deviceRGB),
                          let cb = b.colorAt(x: px, y: py)?.usingColorSpace(.deviceRGB) else { continue }
                    if abs(ca.redComponent - cb.redComponent) > 0.02
                        || abs(ca.greenComponent - cb.greenComponent) > 0.02
                        || abs(ca.blueComponent - cb.blueComponent) > 0.02
                        || abs(ca.alphaComponent - cb.alphaComponent) > 0.02 {
                        count += 1
                    }
                }
            }
            return count
        }
        let display = ItemDisplay()
        let fileIconBefore = display.icon(fi, path: realFile.path)
        let dirIconBefore = display.icon(di, path: realDir.path)
        let fileRepBefore = render(fileIconBefore)
        let dirRepBefore = render(dirIconBefore)
        let fileLinkRep = render(display.icon(fl, path: fileLink.path))
        let dirLinkRep = render(display.icon(dl, path: dirLink.path))
        let brokenLinkRep = render(display.icon(bl, path: brokenLink.path))
        let fileIconAfter = display.icon(fi, path: realFile.path)
        let dirIconAfter = display.icon(di, path: realDir.path)
        let blX = 0..<32, blY = 32..<64
        check(diffPixels(fileRepBefore, fileLinkRep, x: blX, y: blY) > 20,
              "file symlink icon shows a distinct bottom-left badge (issue 5449)")
        check(diffPixels(dirRepBefore, dirLinkRep, x: blX, y: blY) > 20,
              "directory symlink icon shows a distinct bottom-left badge (issue 5449)")
        check(diffPixels(fileRepBefore, brokenLinkRep, x: blX, y: blY) > 20,
              "broken symlink icon shows a distinct bottom-left badge (issue 5449)")
        check(fileIconBefore === fileIconAfter && dirIconBefore === dirIconAfter
              && diffPixels(fileRepBefore, render(fileIconAfter), x: 0..<64, y: 0..<64) == 0
              && diffPixels(dirRepBefore, render(dirIconAfter), x: 0..<64, y: 0..<64) == 0,
              "badging symlinks does not mutate cached regular file or folder icons (issue 5449)")
        let plainThumb = NSImage(size: NSSize(width: 96, height: 96), flipped: false) { r in
            NSColor.systemBlue.setFill(); r.fill(); return true
        }
        let plainThumbRep = render(plainThumb, side: 96)
        let badgedThumbRep = render(display.withLinkBadge(plainThumb), side: 96)
        check(diffPixels(plainThumbRep, badgedThumbRep, x: 0..<48, y: 48..<96) > 50
              && diffPixels(plainThumbRep, render(plainThumb, side: 96), x: 0..<96, y: 0..<96) == 0,
              "withLinkBadge badges a thumbnail at bottom-left without mutating it (issue 5449)")
        done()
    }

    /// 21. a mouse wheel turned down moves the List (filled column by column) sideways (issue 3287).
    private static func listWheel(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("list-wheel")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        for i in 0..<400 {
            FileManager.default.createFile(atPath: dir.appendingPathComponent(String(format: "a file with a long enough name %03d.txt", i)).path, contents: nil)
        }
        let wc = AppDelegate.shared.openWindow(at: dir)
        func waitUntil(_ ready: @escaping () -> Bool, then next: @escaping (Bool) -> Void) {
            let deadline = Date().addingTimeInterval(6)
            func poll() {
                if ready() { return next(true) }
                if Date() >= deadline { return next(false) }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { MainActor.assumeIsolated { poll() } }
            }
            poll()
        }
        // A scroll view does not move for a wheel event made here (it takes only the window's own
        // event stream), so this checks what the List hands on: the wheel turned into sideways.
        func wheelTest() {
            waitUntil({ wc.list.listByColumns && wc.list.tiles.numberOfItems(inSection: 0) == 400 }) { ready in
                var ok = false
                if let cg = CGEvent(scrollWheelEvent2Source: nil, units: .line, wheelCount: 1, wheel1: -3, wheel2: 0, wheel3: 0),
                   let e = NSEvent(cgEvent: cg) {
                    let t = TileCollectionView.sideways(e)
                    ok = e.scrollingDeltaY != 0 && t.scrollingDeltaX == e.scrollingDeltaY && t.scrollingDeltaY == 0
                }
                check(ready && ok, "a mouse wheel moves the List sideways (issue 3287)")
                wc.close()
                done()
            }
        }
        // the folder is read first: a load that ends later would put back the folder's own layout
        waitUntil({ wc.list.folder?.count() == 400 }) { _ in
            // the List fills by columns only without groups; the user's own settings are used,
            // so the layout is put back as it was
            let d = UserDefaults.standard, keys = ["viewMode", "groupBy", "folderLayouts"]
            let was = keys.map { d.object(forKey: $0) }
            wc.list.group(by: .none)
            wc.list.setViewMode(.list)
            for (key, value) in zip(keys, was) {
                if let value { d.set(value, forKey: key) } else { d.removeObject(forKey: key) }
            }
            wheelTest()
        }
    }

    /// 22. HyperSearch (discussion 3314): what it asks Spotlight for, what it keeps of the answer
    /// and in which order, and the panel's keys. Spotlight does not index the scratch folder, so
    /// the rows are given to the panel here, and no real query runs.
    private static func hyperSearch(_ root: URL, then done: @escaping () -> Void) {
        // a copy that never had the switch touched has it off, and no second shortcut
        check(UserDefaults.standard.object(forKey: "hyperSearch") != nil || (!AppSettings.hyperSearch && !GlobalHotKey.holds(.search)),
              "HyperSearch and its shortcut are off until they are switched on")
        check(GlobalHotKey.searchChoices.contains { $0.id == AppSettings.hyperSearchHotKey } && AppSettings.hyperSearchHotKey != AppSettings.globalHotKey,
              "HyperSearch's shortcut is not the one that opens a window")

        let condition = HyperSearchMatch.predicate("rep*rt \"q\" back\\slash why?")
        func found(_ name: String) -> Bool { condition?.evaluate(with: ["kMDItemFSName": name]) ?? false }
        check(HyperSearchMatch.predicate("  ") == nil && HyperSearchMatch.predicate("one") != nil
                && found("My REP*RT \"q\" back\\slash why?.txt") && !found("My report \"q\" back\\slash why?.txt")
                && !found("rep*rt \"q\" back\\slash whyX.txt") && !found("rep*rt back\\slash why?"),
              "HyperSearch asks for every typed word in the name, with * ? \" and \\ as themselves")
        check(HyperSearchMatch.named("It's a Résumé.pdf", ["resume", "it's"]) && !HyperSearchMatch.named("items.txt", ["it's"]),
              "a name that only has the pieces of a typed word is not a result")

        let home = "/Users/someone"
        func kept(_ path: String) -> Bool { HyperSearchMatch.keeps(path, home: home) { $0.hasSuffix(".photoslibrary") || $0.hasSuffix(".app") } }
        check(kept(home + "/Documents/report.pdf") && kept(home + "/Documents/Library/report.pdf") && kept("/Volumes/Disk/report.pdf")
                && kept(home + "/Library/Mobile Documents/com~apple~CloudDocs/report.pdf") && kept(home + "/Library/CloudStorage/Dropbox/report.pdf")
                && kept(home + "/Library/Mobile Documents/com~apple~Keynote/Documents/report.key") && kept(home + "/Pictures/Photos.photoslibrary"),
              "HyperSearch keeps the user's files, the cloud folders in the Library included")
        check(!kept(home + "/Library/Caches/report.pdf") && !kept("/Library/Logs/report.log") && !kept("/System/Library/report.plist")
                && !kept("/usr/share/report") && !kept(home + "/.config/report.toml") && !kept(home + "/code/.git/report")
                && !kept(home + "/Pictures/Photos.photoslibrary/report.db") && !kept("/Applications/Report.app")
                && !kept("/Applications/Report.app/Contents/report.txt") && !kept(home + "/Library/Mobile Documents/com~apple~Keynote/Documents")
                && !kept(home + "/code/node_modules/jest/report.js") && !kept(home + "/code/node_modules") && !kept(home + "/Library"),
              "HyperSearch leaves out the Library and system folders, hidden items, the inside of packages, downloaded code and apps")

        let order = HyperSearchMatch.merge(
            [], with: [home + "/a/b/report.pdf", home + "/my preport.pdf", home + "/annual report.pdf", home + "/report.pdf", home + "/Library/report.pdf", home + "/notes.txt"],
            words: ["report"], home: home) { _ in false }
        check(order.map(\.path) == [home + "/report.pdf", home + "/a/b/report.pdf", home + "/annual report.pdf", home + "/my preport.pdf"],
              "HyperSearch lists a name that starts with the word first, then a word's start, then the nearer item of two alike")
        check(HyperSearchMatch.merge([], with: [home + "/a/reports", home + "/b/report.md"], words: ["report"], home: home) { _ in false }.first?.path == home + "/b/report.md",
              "a file's extension does not put it behind a longer name in HyperSearch")
        check(HyperSearchMatch.merge([], with: [home + "/Pictures/shots/docking", home + "/code/docs", home + "/Documents", home + "/code/doc.js"], words: ["doc"], home: home) { _ in false }
                .map(\.path) == [home + "/Documents", home + "/code/doc.js", home + "/code/docs", home + "/Pictures/shots/docking"],
              "a few typed letters find the folder near the top of the disk before the ones inside projects")
        check(HyperSearchMatch.merge([], with: (0..<200).map { home + "/report \($0).txt" }, words: ["report"], home: home) { _ in false }.count == HyperSearchMatch.kept,
              "HyperSearch keeps the best results only")

        // apps (discussion 3314: "plus apps")
        let apps = root.appendingPathComponent("apps").path
        for folder in ["Zen.app", "Utilities/Term.app", "Big.app/Contents/Helper.app", ".hidden/Old.app", "Chrome Apps.localized/Docs.app"] {
            try? FileManager.default.createDirectory(atPath: apps + "/" + folder, withIntermediateDirectories: true)
        }
        FileManager.default.createFile(atPath: apps + "/notes.txt", contents: Data("1".utf8))
        check(Set(HyperSearchApps.scan([apps]).keys) == [apps + "/Zen.app", apps + "/Utilities/Term.app", apps + "/Big.app", apps + "/Chrome Apps.localized/Docs.app"],
              "HyperSearch lists the apps in the app folders and the folders inside them, not inside an app or a hidden folder")
        let installed = HyperSearchApps.all(home: NSHomeDirectory())
        check(installed["/System/Applications/Calculator.app"] != nil && installed["/System/Library/CoreServices/Finder.app"] != nil
                && !installed.keys.contains { $0.hasPrefix("/System/Library/CoreServices/Finder.app/") || $0.contains("/Library/Application Support/") },
              "HyperSearch knows this Mac's apps and Finder, and not the helpers inside apps")
        let mixed = HyperSearchMatch.merge(
            [], with: [home + "/notes.txt", home + "/Downloads"], apps: ["/System/Applications/Notes.app", "/Applications/Shadow Do.app"],
            words: ["no"], home: home, appName: { $0.hasSuffix("Notes.app") ? "Bilješke" : (($0 as NSString).lastPathComponent as NSString).deletingPathExtension }) { $0.hasSuffix(".app") }
        check(mixed.map(\.path) == ["/System/Applications/Notes.app", home + "/notes.txt"] && mixed.first?.name == "Bilješke" && mixed.first?.isApp == true,
              "HyperSearch lists an app before a file that has the words as well, under the name macOS shows")
        check(HyperSearchMatch.merge([], with: [home + "/Documents"], apps: ["/Applications/Shadowdo.app", "/Applications/Docker.app"], words: ["do"], home: home) { $0.hasSuffix(".app") }
                .map(\.path) == ["/Applications/Docker.app", home + "/Documents"],
              "HyperSearch lists the apps above the files, and an app only when a word of its name starts with the typed word")
        check(HyperSearchMatch.merge([], with: [home + "/settings.gradle.kts", home + "/settings"], apps: ["/System/Applications/System Settings.app"],
                                     words: ["settings"], home: home) { $0.hasSuffix(".app") }.first?.path == "/System/Applications/System Settings.app",
              "an app with a word of its name starting with the typed word comes before the files")

        let dir = root.appendingPathComponent("hyper")
        let folder = dir.appendingPathComponent("Found Folder"), file = dir.appendingPathComponent("found.txt")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        FileManager.default.createFile(atPath: file.path, contents: Data("1".utf8))
        let tool = dir.appendingPathComponent("Tool.app")
        try? FileManager.default.createDirectory(at: tool, withIntermediateDirectories: true)
        let toolRow = HyperSearchRow(tool.path, name: "Tool", isApp: true)
        check(toolRow?.isFolder == false && toolRow?.name == "Tool" && HyperSearchRow(file.path)?.name == "found.txt",
              "an app in HyperSearch is started, not opened as a folder, and shows the name macOS shows")
        func waitUntil(_ ready: @escaping () -> Bool, then next: @escaping (Bool) -> Void) {
            let deadline = Date().addingTimeInterval(5)
            func poll() {
                if ready() { return next(true) }
                if Date() >= deadline { return next(false) }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { MainActor.assumeIsolated { poll() } }
            }
            poll()
        }
        let before = AppDelegate.shared.controllers
        func shows(_ url: URL) -> Bool { AppDelegate.shared.controllers.contains { $0.current.standardizedFileURL == url.standardizedFileURL } }

        HyperSearch.show()
        HyperSearch.demoRows([toolRow, HyperSearchRow(folder.path), HyperSearchRow(file.path)].compactMap { $0 })
        let titled = HyperSearch.demoTitles == [String(localized: "Apps"), String(localized: "Files and folders")]
        HyperSearch.demoRows([folder, file])
        check(titled && HyperSearch.demoTitles == [String(localized: "Files and folders")], "HyperSearch shows the apps and the files under titles of their own")
        let open = HyperSearch.isOpen
        HyperSearch.demoKey(#selector(NSResponder.cancelOperation(_:)))
        check(open && !HyperSearch.isOpen, "Esc closes HyperSearch")

        // the bar look: it opens into the whole card, without a jump at the end of the motion
        let last = HyperSearchBar.opening(HyperSearchBar.openTime - 1, 500)
        check(last.map { abs($0.w - HyperSearchBar.width) < 1 && abs($0.h - 500) < 1 && abs($0.dy) < 1 && $0.content == 1 } == true
                && HyperSearchBar.opening(HyperSearchBar.openTime, 500) == nil, "HyperSearch's bar opens into its whole card")
        let screen = NSRect(x: 100, y: 0, width: 1920, height: 1000)
        let own = HyperSearchBar.place(screen, moved: .zero)
        let far = HyperSearchBar.place(screen, moved: CGSize(width: 9000, height: 9000))
        check(own == NSPoint(x: 1060, y: 720) && far.x + HyperSearchBar.width / 2 == 2004 && far.y == HyperSearchBar.gap + HyperSearchBar.leastHeight,
              "HyperSearch's bar opens in the upper middle, and a moved one stays on the screen")
        let look = AppSettings.hyperSearchBar
        AppSettings.hyperSearchBar = true
        HyperSearch.show()
        HyperSearch.demoRows([toolRow, HyperSearchRow(folder.path), HyperSearchRow(file.path)].compactMap { $0 })
        let barOpen = HyperSearch.isOpen
        let barTitled = HyperSearch.demoTitles == [String(localized: "Apps"), String(localized: "Files and folders")]
        HyperSearch.demoKey(#selector(NSResponder.cancelOperation(_:)))
        AppSettings.hyperSearchBar = look
        check(barOpen && !HyperSearch.isOpen, "Esc closes HyperSearch in the bar look")
        check(barTitled, "HyperSearch's bar shows the apps and the files under titles of their own too")

        // Return on the folder: ↓ from the app crosses the "Files and folders" title to it
        HyperSearch.show()
        HyperSearch.demoRows([toolRow, HyperSearchRow(folder.path), HyperSearchRow(file.path)].compactMap { $0 })
        HyperSearch.demoKey(#selector(NSResponder.moveDown(_:)))
        HyperSearch.demoKey(#selector(NSResponder.insertNewline(_:)))
        waitUntil({ shows(folder) }) { ok in
            check(ok && !HyperSearch.isOpen, "↓ in HyperSearch crosses a section title, and Return on the folder opens it in rustyfiles")
            // ⌘Return on the second row, the file: its folder
            HyperSearch.show()
            HyperSearch.demoRows([folder, file])
            HyperSearch.demoKey(#selector(NSResponder.moveDown(_:)))
            HyperSearch.demoKey(#selector(NSResponder.insertNewline(_:)), reveal: true)
            waitUntil({ shows(dir) }) { ok in
                check(ok && !HyperSearch.isOpen, "⌘Return in HyperSearch shows the item's folder in rustyfiles")
                for wc in AppDelegate.shared.controllers where !before.contains(where: { $0 === wc }) { wc.close() }
                done()
            }
        }
    }

    /// 23. the Columns view: the open folder's rows are laid out as the side columns' rows are
    private static func columnsRows(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default
        let base = root.appendingPathComponent("columns-rows"), dir = base.appendingPathComponent("open")
        for d in ["a-folder", "b.app"] { try? fm.createDirectory(at: dir.appendingPathComponent(d), withIntermediateDirectories: true) }
        fm.createFile(atPath: dir.appendingPathComponent("c.txt").path, contents: Data())
        let d = UserDefaults.standard, keys = ["viewMode", "syncLayout", "adaptiveLayout", "columnViewStartAtFolder", "groupBy"]
        let was = keys.map { d.object(forKey: $0) }
        // (rows grouped by date would each carry a header above the first one)
        AppSettings.groupBy = .none
        AppSettings.columnViewStartAtFolder = false
        AppSettings.syncLayout = true
        AppSettings.adaptiveLayout = false
        let wc = AppDelegate.shared.openWindow(at: dir)
        wc.window?.setContentSize(NSSize(width: 1700, height: 700))
        let list = wc.list
        list.setViewMode(.columns)
        /// the row views of the list, in order
        @MainActor func rows() -> [FileRowView] {
            wc.window?.contentView?.layoutSubtreeIfNeeded()
            return (0..<list.table.numberOfRows).compactMap { list.table.rowView(atRow: $0, makeIfNecessary: true) as? FileRowView }
        }
        @MainActor func name(_ row: Int) -> NameCellView? { list.table.view(atColumn: 0, row: row, makeIfNecessary: true) as? NameCellView }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
            MainActor.assumeIsolated {
                let shown = rows()
                if let side = list.millerLeft.last(where: { $0.dir != nil }), let sideRows = side.documentView, shown.count == 3 {
                    let box = shown[0].convert(shown[0].box, to: nil)
                    let mark = sideRows.convert(NSRect(x: 4, y: 4, width: sideRows.bounds.width - 9, height: ColumnMetrics.rowH), to: nil)
                    check(shown.allSatisfy { $0.frame.height == ColumnMetrics.rowH }, "Columns: the open folder's rows are as high as the side columns' (got \(shown.map(\.frame.height)))")
                    check(box.minY == mark.minY && box.height == mark.height, "Columns: they start on the same line (got \(box.minY) and \(mark.minY))")
                    check(box.width == mark.width && box.minX - list.table.convert(NSPoint.zero, to: nil).x == 4, "Columns: the selection is as wide as in the side columns (got \(box.width) and \(mark.width))")
                    check(shown.map(\.chevron) == [true, false, false], "Columns: an arrow for the folder, none for the package or the file")
                    name(0)?.layoutSubtreeIfNeeded(); name(2)?.layoutSubtreeIfNeeded()
                    check(name(0)?.textField?.frame.maxX == 250 - 5 - 24 + 2 && name(2)?.textField?.frame.maxX == 250 - 5 - 8 + 2, "Columns: names are cut where the side columns cut them")
                } else {
                    check(false, "Columns: the open folder lists three rows beside its parent")
                }
                /// the height of the first name's field, laid out
                @MainActor func fieldHeight() -> CGFloat {
                    name(0)?.layoutSubtreeIfNeeded()
                    return name(0)?.textField?.frame.height ?? 0
                }
                let label = fieldHeight()
                list.table.selectRowIndexes([0], byExtendingSelection: false)
                list.beginRename()
                let editing = fieldHeight()
                check(name(0)?.textField?.isEditable == true && editing >= 20 && editing <= ColumnMetrics.rowH, "Columns: the rename field is high enough for the name (got \(editing))")
                if let field = name(0)?.textField, let editor = field.currentEditor() as? NSTextView {
                    _ = list.control(field, textView: editor, doCommandBy: #selector(NSResponder.cancelOperation(_:)))
                }
                check(name(0)?.textField?.isEditable == false && fieldHeight() == label, "Columns: the field is a label of its old height after a cancelled rename")
                /// the selection after a right click at `x` of the first row, with the last row selected
                @MainActor func rightClicked(_ x: CGFloat) -> IndexSet {
                    list.table.selectRowIndexes([2], byExtendingSelection: false)
                    let spot = NSPoint(x: x, y: list.table.rect(ofRow: 0).midY)
                    if let e = NSEvent.mouseEvent(with: .rightMouseDown, location: list.table.convert(spot, to: nil), modifierFlags: [], timestamp: 0,
                                                  windowNumber: wc.window?.windowNumber ?? 0, context: nil, eventNumber: 0, clickCount: 1, pressure: 1) {
                        _ = list.table.menu(for: e)
                    }
                    return list.table.selectedRowIndexes
                }
                check(rightClicked(250 - 5 - 14) == [0], "Columns: a right click on a folder's arrow is a click on the folder")
                check(rightClicked(180).isEmpty, "Columns: a right click well past the name still opens the folder's own menu")
                list.setViewMode(.details)
                let plain = rows()
                check(plain.count == 3 && plain.allSatisfy { !$0.inColumn && !$0.chevron && $0.frame.height == Metrics.rowHeight && $0.box.minX == 6 }
                    && name(0)?.lead == ListGeometry.lead + 8 && name(0)?.trailPad == 8 && name(0)?.textHeight == nil, "Details after Columns: rows as before")
                for (key, value) in zip(keys, was) { if let value { d.set(value, forKey: key) } else { d.removeObject(forKey: key) } }
                wc.close()
                done()
            }
        }
    }

    /// 23. the file list's scroll bars: they stay overlay when macOS switches to the legacy
    /// style, show only when there is something to scroll, and follow Show scroll bars.
    private static func scrollBars(_ root: URL, then done: @escaping () -> Void) {
        let fm = FileManager.default
        let base = root.appendingPathComponent("scroll-bars"), short = base.appendingPathComponent("short"), long = base.appendingPathComponent("long")
        for d in [short, long] { try? fm.createDirectory(at: d, withIntermediateDirectories: true) }
        fm.createFile(atPath: short.appendingPathComponent("only.txt").path, contents: Data())
        for i in 0..<300 { fm.createFile(atPath: long.appendingPathComponent("\(i).txt").path, contents: Data()) }
        let d = UserDefaults.standard, keys = ["viewMode", "syncLayout", "adaptiveLayout", "columnViewStartAtFolder", "showScrollBars"]
        let was = keys.map { d.object(forKey: $0) }
        AppSettings.columnViewStartAtFolder = false
        AppSettings.syncLayout = true
        AppSettings.adaptiveLayout = false
        AppSettings.showScrollBars = true
        let wc = AppDelegate.shared.openWindow(at: short)
        wc.window?.setContentSize(NSSize(width: 1700, height: 700))
        let list = wc.list
        /// after the listing and the layout have settled
        func later(_ next: @escaping @MainActor () -> Void) {
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { MainActor.assumeIsolated {
                wc.window?.contentView?.layoutSubtreeIfNeeded()
                next()
            } }
        }
        /// what macOS does to every scroll view when a mouse is attached
        @MainActor func switchToLegacy(_ s: NSScrollView) {
            s.scrollerStyle = .legacy
            s.tile()
            s.layoutSubtreeIfNeeded()
        }
        @MainActor func barShown(_ s: NSScrollView) -> Bool { s.hasVerticalScroller && s.verticalScroller?.isHidden == false }
        @MainActor func checkBars(_ what: String, _ s: NSScrollView?, shown: Bool) {
            guard let s else { return check(false, "scroll bars: \(what) has a scroll view") }
            switchToLegacy(s)
            check(s.scrollerStyle == .overlay && s.contentSize.width == s.frame.width,
                  "scroll bars: \(what) stays overlay and keeps its width after macOS switches to legacy (got style \(s.scrollerStyle.rawValue), \(s.contentSize.width) of \(s.frame.width))")
            check(barShown(s) == shown, "scroll bars: \(what) \(shown ? "has a bar" : "has no bar")")
        }
        list.setViewMode(.details)
        later {
            checkBars("a short folder in Details", list.table.enclosingScrollView, shown: false)
            list.setViewMode(.tiles)
            later {
                checkBars("a short folder in Tiles", list.tiles.enclosingScrollView, shown: false)
                list.setViewMode(.columns)
                later {
                    checkBars("a short folder in Columns", list.table.enclosingScrollView, shown: false)
                    checkBars("a side column", list.millerLeft.last(where: { $0.dir != nil }), shown: false)
                    wc.navigate(to: long)
                    later {
                        checkBars("a long folder in Columns", list.table.enclosingScrollView, shown: true)
                        list.setViewMode(.tiles)
                        later {
                            checkBars("a long folder in Tiles", list.tiles.enclosingScrollView, shown: true)
                            AppSettings.showScrollBars = false
                            later {
                                checkBars("Tiles with Show scroll bars off", list.tiles.enclosingScrollView, shown: false)
                                list.setViewMode(.details)
                                later {
                                    checkBars("Details with Show scroll bars off", list.table.enclosingScrollView, shown: false)
                                    AppSettings.showScrollBars = true
                                    later {
                                        checkBars("Details with Show scroll bars on again", list.table.enclosingScrollView, shown: true)
                                        for (key, value) in zip(keys, was) { if let value { d.set(value, forKey: key) } else { d.removeObject(forKey: key) } }
                                        wc.close()
                                        done()
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// 23. a drag let go on a folder's icon goes into the folder, as one let go on its name does
    /// (issue 3800): the picture's view took the drag itself, so nothing happened.
    private static func dropOnPicture(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("drop-icon")
        let fm = FileManager.default
        try? fm.createDirectory(at: dir.appendingPathComponent("folder"), withIntermediateDirectories: true)
        let file = dir.appendingPathComponent("a.txt"), moved = dir.appendingPathComponent("folder/a.txt")
        let grouped = withoutGroups()
        for mode in [ViewMode.details, .tiles, .cards, .list] {
            for part in ["icon", "name"] {
                try? fm.removeItem(at: moved)
                fm.createFile(atPath: file.path, contents: Data("1".utf8))
                let (list, window) = dropList(dir, mode)
                var view: NSView?, label: NSView?
                if mode == .details {
                    let cell = list.table.view(atColumn: 0, row: 0, makeIfNecessary: true) as? NSTableCellView
                    (view, label) = (cell?.imageView, cell?.textField)
                } else if let item = list.tiles.item(at: IndexPath(item: 0, section: 0)) as? TileItem {
                    (view, label) = (item.tile.picture, item.tile.label)
                }
                let on = part == "icon" ? view : label
                if let on { drop(file, at: on.convert(NSPoint(x: on.bounds.midX, y: on.bounds.midY), to: nil), in: list, window) }
                pump(until: { fm.fileExists(atPath: moved.path) })
                check(fm.fileExists(atPath: moved.path) && !fm.fileExists(atPath: file.path),
                      "a file dropped on a folder's \(part) in \(mode) moves into it (issue 3800)")
                window.orderOut(nil)
            }
        }
        grouped()
        springLoading(root, then: done)
    }

    /// A folder a drag rests on opens; one the drag has left, or was given up over, does not.
    private static func springLoading(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("spring"), file = root.appendingPathComponent("spring-from/a.txt"), fm = FileManager.default
        for u in [dir.appendingPathComponent("folder"), file.deletingLastPathComponent()] { try? fm.createDirectory(at: u, withIntermediateDirectories: true) }
        fm.createFile(atPath: file.path, contents: Data("1".utf8))
        let d = UserDefaults.standard, key = "com.apple.springing.delay", grouped = withoutGroups()
        d.set(0.3, forKey: key)
        var steps = [ViewMode.details, .tiles].flatMap { mode in ["rests", "leaves", "ends"].map { (mode: mode, drag: $0) } }
        @MainActor func next() {
            guard !steps.isEmpty else {
                d.removeObject(forKey: key)
                grouped()
                return done()
            }
            let (mode, what) = steps.removeFirst(), (list, window) = dropList(dir, mode)
            var opened = false
            list.onOpenFolder = { _ in opened = true }
            let view: NSView = mode == .details ? list.table : list.tiles
            let row = mode == .details ? list.table.rect(ofRow: 0) : list.tiles.layoutAttributesForItem(at: IndexPath(item: 0, section: 0))?.frame ?? .zero
            let drag = TestDrag(window: window, at: view.convert(NSPoint(x: row.minX + min(row.width / 2, 80), y: row.midY), to: nil), from: nil)
            drag.draggingPasteboard.clearContents()
            drag.draggingPasteboard.writeObjects([file as NSURL])
            _ = view.draggingEntered(drag)
            _ = view.draggingUpdated(drag)
            if what == "leaves" { view.draggingExited(drag) }
            // (as AppKit does: only where the view has it)
            if what == "ends", view.responds(to: #selector(NSView.draggingEnded(_:))) { view.draggingEnded(drag) }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) {
                MainActor.assumeIsolated {
                    check(opened == (what == "rests"), "\(mode): " + (what == "rests" ? "a folder a drag rests on opens" : what == "leaves" ? "a folder the drag has left stays closed" : "a folder stays closed when the drag over it ends"))
                    drag.draggingPasteboard.releaseGlobally()
                    list.onOpenFolder = nil
                    window.orderOut(nil)
                    next()
                }
            }
        }
        next()
    }

    /// 24. a file brought from elsewhere and let go between two tiles raised an exception (issue 3800):
    /// AppKit asks for a view to mark the gap with, and was given a group's header.
    private static func dropInGap(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("drop-gap"), outside = root.appendingPathComponent("drop-gap-from")
        let fm = FileManager.default
        try? fm.createDirectory(at: dir.appendingPathComponent("folder"), withIntermediateDirectories: true)
        try? fm.createDirectory(at: outside, withIntermediateDirectories: true)
        fm.createFile(atPath: dir.appendingPathComponent("b.txt").path, contents: Data("1".utf8))
        let file = outside.appendingPathComponent("a.txt"), arrived = dir.appendingPathComponent("a.txt")
        let grouped = withoutGroups()
        for mode in [ViewMode.tiles, .cards, .list] {
            try? fm.removeItem(at: arrived)
            fm.createFile(atPath: file.path, contents: Data("1".utf8))
            let (list, window) = dropList(dir, mode)
            var between = false
            if let first = list.tiles.layoutAttributesForItem(at: IndexPath(item: 0, section: 0))?.frame,
               let next = list.tiles.layoutAttributesForItem(at: IndexPath(item: 1, section: 0))?.frame {
                // the next tile is beside the first one, or under it where the view runs in one column
                let gap = next.minY == first.minY ? NSPoint(x: (first.maxX + next.minX) / 2, y: first.midY)
                    : NSPoint(x: first.midX, y: (first.maxY + next.minY) / 2)
                between = list.tiles.indexPathForItem(at: gap) == nil
                drop(file, at: list.tiles.convert(gap, to: nil), in: list, window)
                pump(until: { fm.fileExists(atPath: arrived.path) })
            }
            check(between && fm.fileExists(atPath: arrived.path) && !fm.fileExists(atPath: dir.appendingPathComponent("folder/a.txt").path),
                  "a file dropped between two tiles in \(mode) arrives in the open folder (issue 3800)")
            window.orderOut(nil)
        }
        grouped()
        pinBetween(root, then: done)
    }

    /// A folder dropped between two pinned ones is pinned there; it went into one of the two.
    private static func pinBetween(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("pins"), dirs = ["one", "two", "new"].map { dir.appendingPathComponent($0) }, fm = FileManager.default
        for u in dirs { try? fm.createDirectory(at: u, withIntermediateDirectories: true) }
        let d = UserDefaults.standard, was = d.object(forKey: "pinned")
        Pins.save(Array(dirs.prefix(2)))
        let wc = AppDelegate.shared.openWindow(at: dir)
        @MainActor func lists(_ v: NSView) -> [SidebarListView] { ((v as? SidebarListView).map { [$0] } ?? []) + v.subviews.flatMap(lists) }
        @MainActor func names() -> [String] { Pins.load().map(\.lastPathComponent) }
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
            MainActor.assumeIsolated {
                let list = wc.window?.contentView.map(lists)?.first { $0.items.contains { $0.kind == .pinned } }
                @MainActor func gap(_ i: Int) -> NSPoint? { list.flatMap { l in (0..<Int(l.bounds.height)).map { NSPoint(x: 60, y: CGFloat($0)) }.first { l.pinGap(at: $0) == i } } }
                /// a drag of the third folder over these places, let go of at the last one
                @MainActor func drop(_ places: [NSPoint]) {
                    guard let list, let window = wc.window else { return }
                    for (i, p) in places.enumerated() {
                        let drag = TestDrag(window: window, at: list.convert(p, to: nil), from: nil)
                        drag.draggingPasteboard.clearContents()
                        drag.draggingPasteboard.writeObjects([dirs[2] as NSURL])
                        let answer = i == 0 ? list.draggingEntered(drag) : list.draggingUpdated(drag)
                        if i == places.count - 1 {
                            if answer != [] { _ = list.performDragOperation(drag) }
                            list.draggingEnded(drag)
                        }
                        drag.draggingPasteboard.releaseGlobally()
                    }
                }
                let first = gap(0), second = gap(1)
                if let first { drop([first, NSPoint(x: first.x, y: first.y - 8)]) }
                check(names() == ["one", "two", "new"], "on the Pinned heading it is still pinned last, also when the drag came over the edge below it (got \(names()))")
                Pins.save(Array(dirs.prefix(2)))
                if let second { drop([second]) }
                check(names() == ["one", "new", "two"], "a folder dropped between two pinned ones is pinned there (got \(names()))")
                Pins.insert([dirs[1]], at: 0)
                check(names() == ["two", "one", "new"], "one pinned already moves there")
                d.set(was, forKey: "pinned")
                NotificationCenter.default.post(name: .rfPinsChanged, object: nil)
                wc.close()
                // (dropped into a folder instead, it is moved in the background)
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                    check(fm.fileExists(atPath: dirs[2].path), "and stays where it was")
                    done()
                }
            }
        }
    }

    /// 25. files shown from another app ("Show in Finder") go to the tab that already shows their
    /// folder when the switch is on; only a folder no tab shows opens a window.
    /// (Names are compared sorted: they come in list order, which the sort and group settings decide.)
    private static func showInOpenTab(_ root: URL, then done: @escaping () -> Void) {
        let dirs = ["one", "two", "three"].map { root.appendingPathComponent("show/\($0)") }, fm = FileManager.default
        for d in dirs {
            try? fm.createDirectory(at: d, withIntermediateDirectories: true)
            for n in ["a", "b", "c"] { fm.createFile(atPath: d.appendingPathComponent("\(n).txt").path, contents: Data("1".utf8)) }
        }
        let d = UserDefaults.standard, keys = ["externalInNewWindow", "reuseExistingTab"], was = keys.map { d.object(forKey: $0) }
        AppSettings.externalInNewWindow = true
        d.removeObject(forKey: "reuseExistingTab")
        let app = AppDelegate.shared, before = app.controllers.count
        func show(_ dir: Int, _ names: String...) { app.application(NSApp, open: names.map { dirs[dir].appendingPathComponent($0) }) }
        let wc = app.openWindow(at: dirs[0])
        wc.openTab(dirs[1], activate: true)
        func later(_ then: @escaping @MainActor () -> Void) { DispatchQueue.main.asyncAfter(deadline: .now() + 1) { MainActor.assumeIsolated(then) } }
        later {
            show(1, "a.txt")
            check(app.controllers.count == before + 2, "a file shown from another app opens a window until the switch is turned on")
            app.controllers.last!.close()
            AppSettings.reuseExistingTab = true
            wc.list.onTypeToFilter?("b")
            show(1, "c.txt")
            later {
                check(wc.activeTab == 1 && wc.list.selectedNames == ["c.txt"], "a file shown from another app is selected in the open tab, past a filter (\(wc.list.selectedNames))")
                wc.window!.miniaturize(nil)
                show(0, "a.txt", "c.txt")
                later {
                    check(!wc.window!.isMiniaturized, "a minimized window comes back to show the file")
                    check(wc.activeTab == 0 && wc.list.selectedNames.sorted() == ["a.txt", "c.txt"], "files shown from another app go to the tab that has their folder (\(wc.activeTab), \(wc.list.selectedNames))")
                    wc.toggleDualPane(nil)
                    wc.navigate(to: dirs[2])
                    show(0, "b.txt")
                    later {
                        check(wc.list === wc.leftList && wc.list.selectedNames == ["b.txt"], "in a split tab the pane that has the folder is used (\(wc.list.selectedNames))")
                        check(wc.tabURLs.count == 2 && app.controllers.count == before + 1, "no tab or window is added for a folder that is open")
                        wc.toggleDualPane(nil)
                        show(2, "a.txt", "b.txt")
                        later {
                            let new = app.controllers.last!
                            check(app.controllers.count == before + 2 && new.tabURLs.count == 1 && new.list.selectedNames.sorted() == ["a.txt", "b.txt"], "a folder no tab shows opens one window (\(new.list.selectedNames))")
                            new.close()
                            wc.close()
                            for (k, v) in zip(keys, was) { d.set(v, forKey: k) }
                            done()
                        }
                    }
                }
            }
        }
    }

    /// 25. a search's text in the status bar stays with its tab and its pane, and comes back with them.
    private static func searchText(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("search-text")
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        FileManager.default.createFile(atPath: dir.appendingPathComponent("findme.txt").path, contents: nil)
        // the user's own settings are used: put this one back as it was
        let d = UserDefaults.standard, was = d.object(forKey: "performanceInfo")
        AppSettings.performanceInfo = true
        let wc = AppDelegate.shared.openWindow(at: dir)
        let left = wc.leftList.status, right = wc.rightList.status
        let finished = String(localized: "Search finished · \(1.formatted()) found")
        func waitUntil(_ ready: @escaping () -> Bool, then next: @escaping (Bool) -> Void) {
            let deadline = Date().addingTimeInterval(6)
            func poll() {
                if ready() { return next(true) }
                if Date() >= deadline { return next(false) }
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { MainActor.assumeIsolated { poll() } }
            }
            poll()
        }
        waitUntil({ wc.list.folder != nil && !left.performance.isEmpty }) { listed in
            wc.openTab(BrowserTab.searchURL(root: dir, query: "findme"), activate: true)
            waitUntil({ left.performance == finished }) { searched in
                // the folder in a second pane beside the search
                wc.toggleDualPane(nil)
                wc.navigate(to: dir)
                waitUntil({ wc.rightList.url == dir.standardizedFileURL && wc.rightList.folder != nil }) { split in
                    wc.selectPreviousTab(nil)
                    check(listed && left.performance != finished && !left.performance.isEmpty && !left.searching,
                          "another tab shows its own text in the status bar, not the search's (\(left.performance))")
                    wc.selectNextTab(nil)
                    check(searched && split && left.performance == finished && right.performance != finished,
                          "a search's text comes back with its tab, in its own pane (\(left.performance), \(right.performance))")
                    if let was { d.set(was, forKey: "performanceInfo") } else { d.removeObject(forKey: "performanceInfo") }
                    wc.close()
                    done()
                }
            }
        }
    }

    /// A list of its own in a window kept off the screen, so no drag test takes the focus.
    /// Turns grouping off for a test (grouped by date, the folder and the file can land in groups of their own, and
    /// the first row carries a header) and gives back what puts the setting back.
    private static func withoutGroups() -> () -> Void {
        let d = UserDefaults.standard, was = d.object(forKey: "groupBy")
        AppSettings.groupBy = .none
        return { if let was { d.set(was, forKey: "groupBy") } else { d.removeObject(forKey: "groupBy") } }
    }

    private static func dropList(_ dir: URL, _ mode: ViewMode) -> (FileListController, NSWindow) {
        let list = FileListController()
        let window = NSWindow(contentRect: NSRect(x: -30000, y: -30000, width: 900, height: 600), styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        window.contentView = list.card
        window.orderBack(nil)
        // with one layout everywhere the view picked becomes the default: put the setting back after
        let d = UserDefaults.standard, was = d.object(forKey: "viewMode")
        if let folder = try? Folder.open(path: dir.path, column: .name, ascending: true, foldersFirst: true, showHidden: false) {
            list.show(folder, at: dir, selecting: [])
        }
        list.setViewMode(mode, byHand: false)
        if let was { d.set(was, forKey: "viewMode") } else { d.removeObject(forKey: "viewMode") }
        list.card.layoutSubtreeIfNeeded()
        list.tiles.layoutSubtreeIfNeeded()
        pump(until: { false }, seconds: 0.15)
        return (list, window)
    }

    /// Drags `file` to `point` and lets go, handed over as AppKit does it: to the
    /// frontmost view under the point that is registered for what the drag carries.
    private static func drop(_ file: URL, at point: NSPoint, in list: FileListController, _ window: NSWindow) {
        func target(_ view: NSView, _ pb: NSPasteboard) -> NSView? {
            guard !view.isHidden, view.bounds.contains(view.convert(point, from: nil)) else { return nil }
            for sub in view.subviews.reversed() { if let found = target(sub, pb) { return found } }
            return pb.availableType(from: view.registeredDraggedTypes) != nil ? view : nil
        }
        // a file of the open folder is dragged from the list itself, any other from another program
        let own = file.deletingLastPathComponent().lastPathComponent == list.url?.lastPathComponent
        let drag = TestDrag(window: window, at: point, from: own ? (list.viewMode == .details ? list.table : list.tiles) : nil)
        drag.draggingPasteboard.clearContents()
        drag.draggingPasteboard.writeObjects([file as NSURL])
        defer { drag.draggingPasteboard.releaseGlobally() }
        guard let view = target(list.card, drag.draggingPasteboard) else { return }
        var operation = view.draggingEntered(drag)
        if view.responds(to: #selector(NSView.draggingUpdated(_:))) { operation = view.draggingUpdated(drag) }
        if operation == [] {
            if view.responds(to: #selector(NSView.draggingExited(_:))) { view.draggingExited(drag) }
        } else if view.prepareForDragOperation(drag), view.performDragOperation(drag) {
            view.concludeDragOperation(drag)
        }
        if view.responds(to: #selector(NSView.draggingEnded(_:))) { view.draggingEnded(drag) }
    }

    /// ForeignDrop.PromiseCollector handles multi-file single-receiver promises (legacy
    /// NSFilesPromisePboardType drags such as Cyberduck < 9.8), over-delivery, empty fileNames,
    /// and mixed error/success callbacks without trapping on an unbalanced DispatchGroup (issue 6979).
    private static func foreignDropPromises(_ root: URL, then done: @escaping () -> Void) {
        let queue = OperationQueue()
        queue.qualityOfService = .userInitiated

        let u1 = root.appendingPathComponent("p1.txt")
        let u2 = root.appendingPathComponent("p2.txt")
        let u3 = root.appendingPathComponent("p3.txt")
        let sampleError = CocoaError(.fileReadUnknown)

        // Case 1: legacy single receiver delivering 3 promised files
        var multiCalls = 0
        var multiURLs: [URL] = []
        var multiError: Error?
        let multi = ForeignDrop.PromiseCollector { urls, err in
            multiCalls += 1
            multiURLs.append(contentsOf: urls)
            multiError = multiError ?? err
        }
        queue.addOperation {
            multi.record(url: u1, error: nil)
            multi.record(url: u2, error: nil)
            multi.record(url: u3, error: nil)
        }
        multi.expect(3)

        // Case 2: over-delivery beyond expected count (1 expected, 3 callbacks)
        var overCalls = 0
        var overURLs: [URL] = []
        var overError: Error?
        let over = ForeignDrop.PromiseCollector { urls, err in
            overCalls += 1
            overURLs.append(contentsOf: urls)
            overError = overError ?? err
        }
        queue.addOperation {
            over.record(url: u1, error: nil)
            over.record(url: u2, error: nil)
            over.record(url: u3, error: nil)
        }
        over.expect(1)

        // Case 3: empty fileNames (0 expected, 2 late callbacks)
        var emptyCalls = 0
        var emptyURLs: [URL] = []
        var emptyError: Error?
        let empty = ForeignDrop.PromiseCollector { urls, err in
            emptyCalls += 1
            emptyURLs.append(contentsOf: urls)
            emptyError = emptyError ?? err
        }
        queue.addOperation {
            empty.record(url: u1, error: nil)
            empty.record(url: u2, error: nil)
        }
        empty.expect(0)

        // Case 4: mixed error + success (2 expected, 1 error + 1 URL)
        var mixedCalls = 0
        var mixedURLs: [URL] = []
        var mixedError: Error?
        let mixed = ForeignDrop.PromiseCollector { urls, err in
            mixedCalls += 1
            mixedURLs.append(contentsOf: urls)
            mixedError = mixedError ?? err
        }
        queue.addOperation {
            mixed.record(url: u1, error: sampleError)
            mixed.record(url: u2, error: nil)
        }
        mixed.expect(2)

        let deadline = Date().addingTimeInterval(3)
        func poll() {
            let settled = multiURLs.count == 3 && overURLs.count == 3 && emptyURLs.count == 2 && mixedCalls >= 1
            if settled || Date() >= deadline {
                check(multiCalls == 1 && Set(multiURLs) == Set([u1, u2, u3]) && multiError == nil,
                      "multi-file promise receiver batches all 3 files into one completion (issue 6979)")
                check(overCalls == 3 && Set(overURLs) == Set([u1, u2, u3]) && overURLs.count == 3 && overError == nil,
                      "promise receiver over-delivery forwards every extra file without crashing (issue 6979)")
                check(emptyCalls == 2 && Set(emptyURLs) == Set([u1, u2]) && emptyError == nil,
                      "promise receiver with empty fileNames still delivers late callbacks (issue 6979)")
                check(mixedCalls == 1 && mixedURLs == [u2] && mixedError != nil,
                      "promise receiver preserves both the first error and successful files (issue 6979)")
                done()
                return
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { MainActor.assumeIsolated { poll() } }
        }
        poll()
    }

    /// 26. a search in Settings waits for a pause in the typing, then shows what was typed last (issue 7539).
    private static func settingsSearch(then done: @escaping () -> Void) {
        let view = SettingsView(frame: NSRect(x: 0, y: 0, width: 1000, height: 700))
        func titles(_ q: String) -> [String] {
            SettingsPage.allCases.flatMap { SettingsContent.rows($0).filter { $0.searchText.contains(q) }.compactMap(\.title) }
        }
        let before = view.demoTitles, word = String(localized: "Show hidden items").lowercased()
        for n in 1...word.count { view.demoType(String(word.prefix(n))) }
        check(view.demoTitles == before, "typing in the Settings search does not make the results at each letter (issue 7539)")
        // (not `pump`: it runs inside a block of the main queue, which holds back the search's own)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) {
            check(!titles(word).isEmpty && view.demoTitles == titles(word), "the Settings search shows what was typed last (got \(view.demoTitles))")
            view.demoType("")
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) {
                check(view.demoTitles == before, "an emptied Settings search shows the category again")
                done()
            }
        }
    }

    private static func renameCaret(_ root: URL, then finish: @escaping () -> Void) {
        let defaults = UserDefaults.standard
        let previous = defaults.object(forKey: "renameKeepCaret")
        defaults.set(false, forKey: "renameKeepCaret")
        let restore = withoutGroups()
        let fm = FileManager.default
        try? fm.createDirectory(at: root, withIntermediateDirectories: true)
        let original = "01_Report.csv", next = "02_QA.csv"
        for file in [original, next] { fm.createFile(atPath: root.appendingPathComponent(file).path, contents: Data(file.utf8)) }
        let (list, window) = dropList(root, .details)
        func end() { window.orderOut(nil); restore(); defaults.set(previous, forKey: "renameKeepCaret"); finish() }
        guard let folder = list.folder else { check(false, "test folder"); return end() }
        list.sortKey = .name
        list.ascending = true
        list.show(folder, at: root, selecting: [original])
        list.beginRename()
        func arrow(_ down: Bool) {
            guard let editor = window.firstResponder as? NSTextView, let field = list.nameField(list.selectedRows.first ?? 0, make: false) else {
                check(false, "field editor available"); return
            }
            let action = down ? #selector(NSResponder.moveDown(_:)) : #selector(NSResponder.moveUp(_:))
            _ = list.control(field, textView: editor, doCommandBy: action)
        }
        func caret(_ at: Int) -> Bool {
            (window.firstResponder as? NSTextView)?.selectedRange() == NSRange(location: at, length: 0)
        }
        if let editor = window.firstResponder as? NSTextView, let field = list.nameField(list.selectedRows.first ?? 0, make: false) {
            check(!list.control(field, textView: editor, doCommandBy: #selector(NSResponder.moveDown(_:))), "leave arrows to the editor when disabled")
        }
        defaults.set(true, forKey: "renameKeepCaret")
        arrow(false)
        check(caret(0) && list.selectedNames == [original], "Up collapses the selection")
        (window.firstResponder as? NSTextView)?.setSelectedRange(NSRange(location: 3, length: 0))
        arrow(true)
        check(caret(3) && list.selectedNames == [next], "Down preserves caret")
        arrow(true)
        check(caret(3) && list.selectedNames == [next], "last row does not wrap")
        arrow(false)
        check(caret(3) && list.selectedNames == [original], "Up preserves caret")
        let fromEnd = FileListController.RenamePosition(original, utf16: 7, directory: false, fromEnd: true)
        check(fromEnd.offset(in: next, directory: false) == 3, "count from the end of the stem")
        let unicode = FileListController.RenamePosition("👩‍💻한.csv", utf16: 5, directory: false, fromEnd: false)
        check(unicode.offset(in: "가나.txt", directory: false) == 1, "composed characters")
        list.onReload = { [weak list] names, rename in
            guard let list, let current = try? Folder.open(path: root.path, column: .name, ascending: true, foldersFirst: true, showHidden: false) else { return }
            list.show(current, at: root, selecting: names)
            list.focus()
            if rename { list.beginRename() }
        }
        (window.firstResponder as? NSTextView)?.setSelectedRange(NSRange(location: 0, length: 2))
        (window.firstResponder as? NSTextView)?.insertText("99", replacementRange: NSRange(location: NSNotFound, length: 0))
        check(caret(2), "caret after typing")
        arrow(true)
        // (not `pump`: the rename's end comes over the main queue, which does not run again inside the block this test runs in)
        func wait(_ tries: Int) {
            if (list.isRenaming && list.selectedNames == [next]) || tries == 0 {
                check(caret(2) && list.selectedNames == [next] && fm.fileExists(atPath: root.appendingPathComponent("99_Report.csv").path),
                      "renaming and re-sorting keeps the intended next file")
                return end()
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { MainActor.assumeIsolated { wait(tries - 1) } }
        }
        wait(60)
    }

    /// The rows change while a name is being edited: the file now in that row got the name.
    private static func renameTarget(_ root: URL, then done: @escaping () -> Void) {
        renameCaret(root.appendingPathComponent("rename-caret")) { renameTargetRest(root, then: done) }
    }
    private static func renameTargetRest(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("rename-target"), fm = FileManager.default, grouped = withoutGroups()
        func names() -> [String] { ((try? fm.contentsOfDirectory(atPath: dir.path)) ?? []).sorted() }
        /// `files`, with "mine.md" typed as the new name of `file` and not yet confirmed.
        func typing(_ files: [String], renaming file: String, _ mode: ViewMode) -> (FileListController, NSWindow, Bool) {
            try? fm.removeItem(at: dir)
            try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
            for f in files { fm.createFile(atPath: dir.appendingPathComponent(f).path, contents: Data(f.utf8)) }
            let (list, window) = dropList(dir, mode)
            if let folder = list.folder { list.show(folder, at: dir, selecting: [file]) }
            list.beginRename()
            let editor = window.firstResponder as? NSTextView
            editor?.insertText("mine.md", replacementRange: NSRange(location: 0, length: (file as NSString).length))
            return (list, window, editor?.string == "mine.md")
        }
        func content(_ name: String) -> String? { try? String(contentsOf: dir.appendingPathComponent(name), encoding: .utf8) }
        for mode in [ViewMode.details, .columns, .tiles] {
            var (list, window, typed) = typing(["b.md"], renaming: "b.md", mode)
            fm.createFile(atPath: dir.appendingPathComponent("a.md").path, contents: Data("a.md".utf8))
            if let now = try? Folder.open(path: dir.path, column: .name, ascending: true, foldersFirst: true, showHidden: false) {
                list.show(now, at: dir, selecting: ["a.md"])
            }
            check(list.selectedNames == ["a.md"], "\(mode): listing the folder again during a rename selects what it should (got \(list.selectedNames))")
            list.focus()
            pump(until: { names().contains("mine.md") }, seconds: 2)
            check(typed && names() == ["a.md", "mine.md"] && content("mine.md") == "b.md" && !list.isRenaming,
                  "\(mode): a new file above does not take the name typed for another (got \(names()))")
            window.orderOut(nil)

            (list, window, typed) = typing(["a.md", "xb.md", "xc.md"], renaming: "xb.md", mode)
            list.filter = "x"
            list.focus()
            pump(until: { names().contains("mine.md") }, seconds: 2)
            check(typed && names() == ["a.md", "mine.md", "xc.md"] && content("mine.md") == "xb.md" && !list.isRenaming,
                  "\(mode): rows that change places do not move the name typed to another file (got \(names()))")
            window.orderOut(nil)
        }
        grouped()
        done()
    }

    /// A name that is refused kept showing in the list, as if the item had it.
    private static func refusedName(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("refused-name"), fm = FileManager.default, grouped = withoutGroups()
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        for f in ["a.txt", "taken.txt"] { fm.createFile(atPath: dir.appendingPathComponent(f).path, contents: Data("a".utf8)) }
        @MainActor func next(_ cases: ArraySlice<(ViewMode, String, String)>) {
            guard let (mode, name, what) = cases.first else { grouped(); return clickRename(dir, then: done) }
            let (list, window) = dropList(dir, mode)
            var error: String?
            list.onError = { error = $0 }
            if let folder = list.folder { list.show(folder, at: dir, selecting: ["a.txt"]) }
            list.beginRename()
            let editor = window.firstResponder as? NSTextView
            editor?.insertText(name, replacementRange: NSRange(location: 0, length: 5))
            let typed = editor?.string == name
            list.focus()
            // (not pumped: the answer comes on the main queue, which this runs on)
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
                MainActor.assumeIsolated {
                    let shown = list.folder?.rowOf(name: "a.txt").flatMap { list.nameField(Int($0), make: false)?.stringValue }
                    check(typed && error != nil && shown == "a.txt",
                          "\(mode): after \(what) is refused the old name shows again (got \(shown?.prefix(20) ?? "none"), \(error == nil ? "not refused" : "refused"))")
                    window.orderOut(nil)
                    next(cases.dropFirst())
                }
            }
        }
        next([(.details, "a/b.txt", "a name with a slash"), (.columns, String(repeating: "x", count: 300) + ".txt", "a name that is too long"),
              (.tiles, "taken.txt", "another file's name")])
    }

    /// A slow second click on the name of the item selected renames it in the grid layouts too.
    private static func clickRename(_ dir: URL, then done: @escaping () -> Void) {
        // (the test's app is not in front, so no window of it has the keyboard)
        final class KeyWindow: NSWindow { override var isKeyWindow: Bool { true } }
        // the first item is a folder: opening it opens no other program
        try? FileManager.default.createDirectory(at: dir.appendingPathComponent("folder"), withIntermediateDirectories: true)
        @MainActor func next(_ modes: ArraySlice<ViewMode>) {
            guard let mode = modes.first else { return done() }
            let (list, plain) = dropList(dir, mode)
            let window = KeyWindow(contentRect: plain.frame, styleMask: [.borderless], backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.contentView = list.card
            window.orderBack(nil)
            list.card.layoutSubtreeIfNeeded()
            window.makeFirstResponder(list.tiles)
            var opened = 0
            list.onOpenFolder = { _ in opened += 1 }
            /// A click on the first item's name, or on its picture; `then` a moment later, with whether its name is edited.
            @MainActor func click(name: Bool, times: Int = 1, then: @escaping @MainActor (Bool) -> Void) {
                guard let tile = (list.tiles.item(at: IndexPath(item: 0, section: 0)) as? TileItem)?.tile else { return then(false) }
                let label = tile.label, text = label.cell?.cellSize(forBounds: label.bounds) ?? .zero
                let p = name ? label.convert(NSPoint(x: label.alignment == .center ? label.bounds.midX : text.width / 2, y: text.height / 2), to: nil)
                    : tile.picture.convert(NSPoint(x: tile.picture.bounds.midX, y: tile.picture.bounds.midY), to: nil)
                for count in 1...times {
                    let events = [NSEvent.EventType.leftMouseDown, .leftMouseUp].compactMap {
                        NSEvent.mouseEvent(with: $0, location: p, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                                           context: nil, eventNumber: 0, clickCount: count, pressure: 1)
                    }
                    // through the window, as a click comes: to the tile under it, and from there to the grid
                    NSApp.postEvent(events[1], atStart: false)
                    window.sendEvent(events[0])
                    while let up = window.nextEvent(matching: .leftMouseUp, until: .distantPast, inMode: .eventTracking, dequeue: true) { window.sendEvent(up) }
                }
                DispatchQueue.main.asyncAfter(deadline: .now() + NSEvent.doubleClickInterval + 0.3) { MainActor.assumeIsolated { then(list.isRenaming) } }
            }
            click(name: true) { first in
                let picked = list.selectedNames.count == 1
                click(name: false) { picture in
                    click(name: true, times: 2) { double in
                        check(opened == 1 && !double, "\(mode): a double click on the name of the item selected opens it and does not rename (opened \(opened))")
                        click(name: true) { second in
                            check(picked && !first && !picture && second,
                                  "\(mode): a second click on a name renames (first click \(first), on the picture \(picture), second \(second))")
                            window.orderOut(nil)
                            plain.orderOut(nil)
                            next(modes.dropFirst())
                        }
                    }
                }
            }
        }
        next([.tiles, .cards, .list])
    }

    /// The keys that edit text stay with a name being edited: as menu shortcuts they came to the files first, and
    /// ⌘⌫ put the file in the Trash.
    private static func keysWhileRenaming(_ root: URL, then done: @escaping () -> Void) {
        let dir = root.appendingPathComponent("rename-keys"), file = dir.appendingPathComponent("a.txt"), fm = FileManager.default
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        fm.createFile(atPath: file.path, contents: Data("a".utf8))
        let wc = AppDelegate.shared.openWindow(at: dir)
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
            MainActor.assumeIsolated {
                guard let window = wc.window else { check(false, "a window for the rename's keys"); return done() }
                /// Whether the menu bar has the command on. (the test's app is not in front, so the menu bar cannot find the window itself)
                @MainActor func on(_ action: Selector, _ target: NSMenuItemValidation) -> Bool {
                    target.validateMenuItem(NSMenuItem(title: "", action: action, keyEquivalent: ""))
                }
                let undo = Selector(("undo:")), files = [#selector(BrowserWindowController.moveToTrash(_:)), #selector(BrowserWindowController.goUp(_:)), #selector(BrowserWindowController.openSelection(_:))]
                // a file operation to take back, whatever ran before
                FileUndo.shared.record(.moves([(from: file, to: file)]), title: "test")
                wc.list.selectAllItems()
                check(files.allSatisfy { on($0, wc) } && on(undo, window), "with the list in use, Trash, Up, Open and Undo are on")
                wc.list.beginRename()
                let editor = window.firstResponder as? NSTextView
                check(editor != nil && files.allSatisfy { !on($0, wc) }, "while renaming, Trash, Up and Open are off")
                check(!on(undo, window), "while renaming with nothing typed, ⌘Z does not take back a file operation")
                // ⌘⌫ as it comes: the menu bar leaves it, the text takes it
                let menu = NSMenu(), item = NSMenuItem(title: "", action: files[0], keyEquivalent: "\u{8}")
                item.target = wc
                menu.addItem(item)
                if let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: window.windowNumber, context: nil,
                                            characters: "\u{7f}", charactersIgnoringModifiers: "\u{7f}", isARepeat: false, keyCode: 51), !menu.performKeyEquivalent(with: e) {
                    window.sendEvent(e)
                }
                check(editor?.string == ".txt" && fm.fileExists(atPath: file.path), "⌘⌫ while renaming deletes text, not the file (got \(editor?.string ?? "-"))")
                check(on(undo, window), "with something typed, ⌘Z is on again")
                window.tryToPerform(undo, with: nil)
                check(editor?.string == "a.txt" && fm.fileExists(atPath: file.path), "⌘Z while renaming takes the typing back (got \(editor?.string ?? "-"))")
                editor?.doCommand(by: #selector(NSResponder.cancelOperation(_:)))
                check(!wc.list.isRenaming && files.allSatisfy { on($0, wc) } && on(undo, window), "after the rename they are on again")
                FileUndo.shared.manager.removeAllActions()
                wc.close()
                done()
            }
        }
    }

    private static func pump(until ready: () -> Bool, seconds: TimeInterval = 4) {
        let deadline = Date().addingTimeInterval(seconds)
        while !ready() && Date() < deadline { RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.05)) }
    }
}

/// A drag made up for the tests: no mouse is moved.
private final class TestDrag: NSObject, NSDraggingInfo {
    let draggingDestinationWindow: NSWindow?
    let draggingLocation: NSPoint
    let draggingSource: Any?
    let draggingPasteboard = NSPasteboard.withUniqueName()
    let draggingSequenceNumber = Int.random(in: 1...1_000_000)
    var draggingSourceOperationMask: NSDragOperation { [.copy, .move] }
    var draggedImageLocation: NSPoint { draggingLocation }
    var draggedImage: NSImage? { nil }
    var draggingFormation: NSDraggingFormation = .default
    var animatesToDestination = false
    var numberOfValidItemsForDrop = 1
    var springLoadingHighlight: NSSpringLoadingHighlight { .none }
    /// NSTableView keeps its answer on the drag it is given.
    @objc var _lastDragDestinationOperation: UInt = 0

    init(window: NSWindow, at point: NSPoint, from source: Any?) {
        draggingDestinationWindow = window
        draggingLocation = point
        draggingSource = source
    }

    func slideDraggedImage(to screenPoint: NSPoint) {}
    func enumerateDraggingItems(options: NSDraggingItemEnumerationOptions = [], for view: NSView?, classes: [AnyClass], searchOptions: [NSPasteboard.ReadingOptionKey: Any] = [:], using block: @escaping (NSDraggingItem, Int, UnsafeMutablePointer<ObjCBool>) -> Void) {}
    func resetSpringLoading() {}
}
