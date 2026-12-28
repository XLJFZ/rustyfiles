// From macos: swiftc Sources/RustyFiles/GoogleDriveLink.swift Tests/GoogleDriveLinkTests.swift -o drive-test && ./drive-test
import Foundation

@main
struct GoogleDriveLinkTests {
    static func main() throws {
        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? fm.removeItem(at: root) }
        let folder = root.appendingPathComponent("GoogleDrive-test/My Drive/Test Folder")
        try fm.createDirectory(at: folder, withIntermediateDirectories: true)
        let openURL = "user.drive.item_open_url"
        let id = "Synthetic_01-Ab"
        let base = "https://drive.google.com/drive/folders/"
        let suffix = "?usp=sharing&resourcekey=0-Test&extra=a%2fb%2Bz#part"
        let full = base + id + suffix
        func set(_ url: URL, _ key: String, _ value: String) {
            precondition(setxattr(url.path, key, value, value.utf8.count, 0, 0) == 0)
        }
        var count = 0
        func check(_ url: URL, _ expected: String? = nil, line: UInt = #line) {
            let actual = GoogleDriveLink.item(url, cloudStorage: root)
            precondition(actual == expected, "Unexpected result at line \(line): \(String(describing: actual))")
            count += 1
        }
        check(folder)
        set(folder, "user.drive.id", id)
        check(folder, base + id)
        precondition(removexattr(folder.path, "user.drive.id", 0) == 0)
        set(folder, "com.google.drivefs.item-id", id)
        check(folder, base + id)
        precondition(removexattr(folder.path, "com.google.drivefs.item-id", 0) == 0)
        check(folder)
        for bad in ["", base + "local-1234567890", base + "root", base + id + "/extra", full + "\n",
                    full.replacingOccurrences(of: "https:", with: "http:"),
                    full.replacingOccurrences(of: ".com/", with: ".com.example.org/"),
                    full.replacingOccurrences(of: ".com/", with: ".com@other.example/"),
                    full.replacingOccurrences(of: "/drive/", with: "/drive/u/x/"),
                    base + id + "?bad=%zz", base + id + "?" + String(repeating: "x", count: 9000)] {
            set(folder, openURL, bad)
            check(folder)
        }
        set(folder, openURL, full)
        check(folder, full)
        for bad in ["", id.lowercased(), id + "x", "local-" + id, String(repeating: "x", count: 129)] {
            set(folder, "user.drive.id", bad)
            check(folder)
        }
        set(folder, "user.drive.id", id)
        for valid in [base + id, full, "https://drive.google.com/drive/u/0/folders/" + id + suffix] {
            set(folder, openURL, valid)
            check(folder, valid)
        }
        set(folder, "user.drive.uncommitted", "1")
        check(folder)
        let file = folder.appendingPathComponent("file")
        try Data().write(to: file)
        set(file, openURL, full)
        check(file)
        set(file, "user.drive.id", id)
        check(file)
        precondition(removexattr(file.path, openURL, 0) == 0)
        check(file, "https://drive.google.com/file/d/" + id + "/view")
        let view = "https://drive.google.com/file/d/" + id + "/view"
        for valid in [view, view + suffix, "https://drive.google.com/file/u/2/d/" + id + "/view" + suffix] {
            set(file, openURL, valid)
            check(file, valid)
        }
        set(file, "user.drive.id", id.lowercased())
        check(file)
        set(file, "user.drive.id", id)
        for invalid in [view + "/extra", view + " ", view.replacingOccurrences(of: "https:", with: "http:"),
                        view.replacingOccurrences(of: "/view", with: "/edit"),
                        view.replacingOccurrences(of: id, with: "local-" + id),
                        view.replacingOccurrences(of: ".com/", with: ".com:443/"),
                        view.replacingOccurrences(of: "/d/", with: "/u/-1/d/"),
                        "https://docs.google.com/document/d/" + id + "/edit"] {
            set(file, openURL, invalid)
            check(file)
        }
        precondition(removexattr(folder.path, "user.drive.uncommitted", 0) == 0)
        set(folder, openURL, view)
        check(folder)
        for (ext, kind) in [("gdoc", "document"), ("gsheet", "spreadsheets"), ("gslides", "presentation")] {
            let doc = folder.appendingPathComponent("Test." + ext)
            try Data().write(to: doc)
            let edit = "https://docs.google.com/" + kind + "/d/" + id + "/edit"
            set(doc, "user.drive.id", id)
            check(doc, edit)
            for valid in [edit, edit.replacingOccurrences(of: "/d/", with: "/u/12/d/") + suffix] {
                set(doc, openURL, valid)
                check(doc, valid)
            }
            for invalid in [view, full, edit + "/extra", edit.replacingOccurrences(of: id, with: id + "x"),
                            edit.replacingOccurrences(of: kind, with: kind == "document" ? "presentation" : "document"),
                            edit.replacingOccurrences(of: "docs.google.com", with: "docs.google.com.example.org"),
                            edit.replacingOccurrences(of: "/edit", with: "/view")] {
                set(doc, openURL, invalid)
                check(doc)
            }
            set(folder, openURL, edit)
            check(folder)
            precondition(removexattr(doc.path, "user.drive.id", 0) == 0)
            precondition(removexattr(doc.path, openURL, 0) == 0)
        }
        precondition(removexattr(folder.path, openURL, 0) == 0)
        precondition(removexattr(folder.path, "user.drive.id", 0) == 0)
        check(folder)
        let other = root.appendingPathComponent("GoogleDriveFake/Test")
        try fm.createDirectory(at: other, withIntermediateDirectories: true)
        set(other, openURL, full)
        check(other)
        let link = folder.appendingPathComponent("link")
        try fm.createSymbolicLink(at: link, withDestinationURL: folder)
        set(link, openURL, full)
        set(link, "user.drive.id", id)
        check(link)
        print("PASS \(count) Google Drive xattr checks")
    }
}
