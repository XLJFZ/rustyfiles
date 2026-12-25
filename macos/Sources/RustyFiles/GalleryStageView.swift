import AppKit
import QuickLookThumbnailing

/// Large preview stage shown above the horizontal filmstrip in Gallery view (`ViewMode.gallery`).
@MainActor
final class GalleryStageView: FlippedView {
    private let imageView = NSImageView()
    private let titleLabel = NSTextField(labelWithString: "")
    private let metaLabel = NSTextField(labelWithString: "")
    private let divider = NSBox()
    private var currentURL: URL?
    private var token = 0

    override init(frame: NSRect) {
        super.init(frame: frame)
        imageView.imageScaling = .scaleProportionallyUpOrDown
        imageView.imageAlignment = .alignCenter
        addSubview(imageView)

        titleLabel.font = .systemFont(ofSize: 13, weight: .semibold)
        titleLabel.alignment = .center
        titleLabel.lineBreakMode = .byTruncatingMiddle
        addSubview(titleLabel)

        metaLabel.font = .systemFont(ofSize: 11)
        metaLabel.textColor = .secondaryLabelColor
        metaLabel.alignment = .center
        addSubview(metaLabel)

        divider.boxType = .separator
        addSubview(divider)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError() }

    override func layout() {
        super.layout()
        let b = bounds
        let footerH: CGFloat = 44
        let pad: CGFloat = 18
        imageView.frame = NSRect(x: pad, y: pad, width: max(0, b.width - pad * 2), height: max(0, b.height - footerH - pad * 2))
        titleLabel.frame = NSRect(x: pad, y: b.height - footerH + 4, width: max(0, b.width - pad * 2), height: 18)
        metaLabel.frame = NSRect(x: pad, y: b.height - footerH + 22, width: max(0, b.width - pad * 2), height: 16)
        divider.frame = NSRect(x: 0, y: b.height - 1, width: b.width, height: 1)
    }

    func show(_ url: URL?, sizeText: String = "") {
        guard url != currentURL else { return }
        currentURL = url
        token += 1
        let myToken = token

        guard let url else {
            imageView.image = nil
            titleLabel.stringValue = ""
            metaLabel.stringValue = ""
            return
        }

        titleLabel.stringValue = FileManager.default.displayName(atPath: url.path)
        metaLabel.stringValue = sizeText
        imageView.image = NSWorkspace.shared.icon(forFile: url.path)

        let scale = window?.backingScaleFactor ?? 2
        let req = QLThumbnailGenerator.Request(
            fileAt: url,
            size: CGSize(width: 1024, height: 768),
            scale: scale,
            representationTypes: .thumbnail
        )
        QLThumbnailGenerator.shared.generateBestRepresentation(for: req) { [weak self] rep, _ in
            guard let img = rep?.nsImage else { return }
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    guard let self, self.token == myToken else { return }
                    self.imageView.image = img
                }
            }
        }
    }
}
