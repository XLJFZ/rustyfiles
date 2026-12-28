import AppKit

/// HyperSearch's "bar" look (Settings › General › Startup, off until it is switched on): a narrow
/// card with large round corners that opens in the upper part of the screen, its top edge at a
/// fixed height, and springs open out of a small drop. The Windows app has the same
/// (quick_search/bar_look.rs); the measures and the motion are the same here.
extension AppSettings {
    static var hyperSearchBar: Bool {
        get { UserDefaults.standard.bool(forKey: "hyperSearchBar") }
        set {
            UserDefaults.standard.set(newValue, forKey: "hyperSearchBar")
            NotificationCenter.default.post(name: .rfSettingsChanged, object: nil, userInfo: ["key": "hyperSearchBar"])
        }
    }

    /// How far (right, down) the user has moved the bar from its own place; zero: not moved.
    static var hyperSearchBarMoved: CGSize {
        get {
            let d = UserDefaults.standard
            return CGSize(width: d.double(forKey: "hyperSearchBarRight"), height: d.double(forKey: "hyperSearchBarDown"))
        }
        set {
            UserDefaults.standard.set(Double(newValue.width), forKey: "hyperSearchBarRight")
            UserDefaults.standard.set(Double(newValue.height), forKey: "hyperSearchBarDown")
            NotificationCenter.default.post(name: .rfSettingsChanged, object: nil, userInfo: ["key": "hyperSearchBarMoved"])
        }
    }
}

enum HyperSearchBar {
    static let width: CGFloat = 560
    static let fieldHeight: CGFloat = 50
    static let rowHeight: CGFloat = 46
    static let footerHeight: CGFloat = 28
    /// Above and below the rows.
    static let listInset: CGFloat = 8
    static let radius: CGFloat = 22
    static let rowRadius: CGFloat = 10
    /// Where the top edge is, as a part of the screen's height. It stays there: the list grows below the field.
    static let top: CGFloat = 0.28
    /// What stays free between the card and the screen's edges.
    static let gap: CGFloat = 16
    /// The list scrolls from this height on.
    static let listMax: CGFloat = 452
    /// A bar moved far down still has this much height for its results.
    static let leastHeight: CGFloat = 280

    /// The card's middle and top edge on a screen, `moved` from its own place and never out of the screen.
    static func place(_ area: NSRect, moved: CGSize) -> NSPoint {
        let half = width / 2
        let x = max(min(area.midX + moved.width, area.maxX - gap - half), area.minX + gap + half)
        let y = min(max(area.maxY - area.height * top - moved.height, area.minY + gap + leastHeight), area.maxY - gap)
        return NSPoint(x: x, y: y)
    }

    // MARK: the opening motion (pure: the time is an argument)

    private static let drop: CGFloat = 26
    private static let fall: CGFloat = 90
    static let openTime: CGFloat = 520

    /// The card while it opens: its size, how far its top is below its resting place, and how much of its content shows.
    struct Shape {
        var w: CGFloat
        var h: CGFloat
        var dy: CGFloat
        var content: CGFloat
    }

    /// A damped spring from 0 to 1: `period` ms, `bounce` 0 (none) to 1 (never at rest).
    private static func spring(_ ms: CGFloat, period: CGFloat, bounce: CGFloat) -> CGFloat {
        guard ms > 0 else { return 0 }
        let w = 2 * CGFloat.pi / period
        let damp = 1 - bounce
        let wd = w * sqrt(1 - damp * damp)
        return 1 - exp(-damp * w * ms) * (cos(wd * ms) + damp * w / wd * sin(wd * ms))
    }

    /// The card `ms` after the shortcut, for content `h` tall. nil: at rest.
    static func opening(_ ms: CGFloat, _ h: CGFloat) -> Shape? {
        guard ms < openTime else { return nil }
        let land = (fieldHeight - drop) / 2
        if ms < fall {
            let t = max(ms / fall, 0)
            return Shape(w: drop, h: drop, dy: -drop + (land + drop) * t * t, content: 0)
        }
        let t = ms - fall
        let wide = spring(t, period: 300, bounce: 0.18)
        let tall = spring(t, period: 240, bounce: 0.2)
        return Shape(w: drop + (width - drop) * wide, h: drop + (h - drop) * tall, dy: land * (1 - tall), content: min(max((t - 60) / 120, 0), 1))
    }

    // MARK: the matched letters

    /// `name` with the places of the typed words marked.
    static func title(_ name: String, words: [String], _ p: Palette, _ para: NSParagraphStyle) -> NSAttributedString {
        let s = NSMutableAttributedString(
            string: name, attributes: [.font: NSFont.systemFont(ofSize: 13, weight: .medium), .foregroundColor: p.text, .paragraphStyle: para])
        for word in words {
            if let r = name.range(of: word, options: [.caseInsensitive, .diacriticInsensitive]) {
                s.addAttributes([.font: NSFont.systemFont(ofSize: 13, weight: .bold), .foregroundColor: p.accent], range: NSRange(r, in: name))
            }
        }
        return s
    }
}

/// The card: its ground, its edge and the two lines between the field, the list and the footer.
final class HyperSearchCard: NSView {
    /// Whether there is anything under the field, and so lines to draw.
    var open = false { didSet { needsDisplay = true } }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.masksToBounds = true
        layer?.cornerCurve = .continuous
    }

    required init?(coder: NSCoder) { fatalError() }

    override func setFrameSize(_ size: NSSize) {
        super.setFrameSize(size)
        layer?.cornerRadius = min(HyperSearchBar.radius, min(size.width, size.height) / 2)
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        let p = Palette.of(self)
        p.cardBg.withAlphaComponent(1).setFill()
        bounds.fill()
        if open {
            p.divider.setFill()
            NSRect(x: 0, y: bounds.height - HyperSearchBar.fieldHeight, width: bounds.width, height: 1).fill()
            NSRect(x: 0, y: HyperSearchBar.footerHeight, width: bounds.width, height: 1).fill()
        }
        let r = min(HyperSearchBar.radius, min(bounds.width, bounds.height) / 2)
        p.border.setStroke()
        NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: r, yRadius: r).stroke()
    }

    override func viewDidChangeEffectiveAppearance() { needsDisplay = true }
}

/// rustyfiles' icon at the start of the bar, and the bar's handle: a drag moves the bar, a double
/// click puts it back in its own place.
final class HyperSearchHandle: NSImageView {
    var onMoved: (() -> Void)?
    var onHome: (() -> Void)?

    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    override func resetCursorRects() { addCursorRect(bounds, cursor: .openHand) }

    // (not `performDrag`: it can return before the button is let go, and the new place would not be kept)
    private var grabbed: (pointer: NSPoint, origin: NSPoint)?
    private var dragged = false

    override func mouseDown(with event: NSEvent) {
        dragged = false
        grabbed = nil
        if event.clickCount >= 2 {
            onHome?()
        } else if let window {
            grabbed = (NSEvent.mouseLocation, window.frame.origin)
        }
    }

    override func mouseDragged(with event: NSEvent) {
        guard let grabbed, let window else { return }
        let at = NSEvent.mouseLocation
        dragged = true
        window.setFrameOrigin(NSPoint(x: grabbed.origin.x + at.x - grabbed.pointer.x, y: grabbed.origin.y + at.y - grabbed.pointer.y))
    }

    override func mouseUp(with event: NSEvent) {
        grabbed = nil
        if dragged { onMoved?() }
        dragged = false
    }
}

/// The bar's list: the row under the moving pointer is the selected one.
final class HyperSearchBarTable: NSTableView {
    private var area: NSTrackingArea?

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let area { removeTrackingArea(area) }
        let new = NSTrackingArea(rect: .zero, options: [.mouseMoved, .activeAlways, .inVisibleRect], owner: self)
        addTrackingArea(new)
        area = new
    }

    override func mouseMoved(with event: NSEvent) {
        let under = row(at: convert(event.locationInWindow, from: nil))
        // a section's title is passed by
        if under >= 0, under != selectedRow, delegate?.tableView?(self, shouldSelectRow: under) != false {
            selectRowIndexes([under], byExtendingSelection: false)
        }

    }
}

/// The selected row of the bar: a wash and an edge in the accent colour, and the Return sign.
final class HyperSearchBarRow: NSTableRowView {
    override func drawSelection(in dirtyRect: NSRect) {
        let p = Palette.of(self)
        let shape = NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: HyperSearchBar.rowRadius, yRadius: HyperSearchBar.rowRadius)
        p.accent.withAlphaComponent(0.14).setFill()
        shape.fill()
        p.accent.withAlphaComponent(0.45).setStroke()
        shape.stroke()
        let sign = NSAttributedString(string: "↩", attributes: [.font: NSFont.systemFont(ofSize: 11, weight: .semibold), .foregroundColor: p.textTertiary])
        let size = sign.size()
        sign.draw(at: NSPoint(x: bounds.maxX - 12 - size.width, y: bounds.midY - size.height / 2))
    }
}
