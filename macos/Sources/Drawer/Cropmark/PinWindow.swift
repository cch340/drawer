import AppKit

/// A screenshot floating above all other windows.
/// Drag to move · scroll to resize · double-click or Esc to close · right-click for options.
final class PinWindowController: NSWindowController, NSWindowDelegate {
    var onClose: ((PinWindowController) -> Void)?

    private let image: CGImage
    private let scale: CGFloat

    init(image: CGImage, scale: CGFloat) {
        self.image = image
        self.scale = max(scale, 1)

        let natural = NSSize(width: CGFloat(image.width) / self.scale, height: CGFloat(image.height) / self.scale)
        let visible = (NSScreen.underMouse ?? NSScreen.main)?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        let fit = min(1, visible.width * 0.8 / natural.width, visible.height * 0.8 / natural.height)
        let size = NSSize(width: natural.width * fit, height: natural.height * fit)
        let frame = NSRect(x: visible.midX - size.width / 2, y: visible.midY - size.height / 2,
                           width: size.width, height: size.height)

        let window = PinWindow(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
        window.level = .floating
        window.isOpaque = false
        window.backgroundColor = .clear
        window.hasShadow = true
        window.isReleasedWhenClosed = false
        window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        window.contentAspectRatio = natural
        super.init(window: window)
        window.delegate = self

        let view = PinView(frame: NSRect(origin: .zero, size: size), image: image, naturalSize: natural)
        view.autoresizingMask = [.width, .height]
        view.onClose = { [weak self] in self?.close() }
        view.onCopy = { [weak self] in self?.copy(nil) }
        window.contentView = view
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func present() {
        NSApp.comeForward()
        window?.makeKeyAndOrderFront(nil)
    }

    @objc func copy(_ sender: Any?) {
        if ImageExport.copyToClipboard(image, scale: scale) { Toast.show("Copied image", symbol: "doc.on.doc.fill") }
    }

    func windowWillClose(_ notification: Notification) {
        onClose?(self)
    }
}

final class PinWindow: NSWindow {
    override var canBecomeKey: Bool { true }
}

final class PinView: NSView {
    var onClose: (() -> Void)?
    var onCopy: (() -> Void)?
    private let naturalSize: NSSize
    private let closeButton = NSButton()

    init(frame: NSRect, image: CGImage, naturalSize: NSSize) {
        self.naturalSize = naturalSize
        super.init(frame: frame)
        wantsLayer = true
        layer?.contents = image
        layer?.contentsGravity = .resize
        layer?.cornerRadius = 4
        layer?.masksToBounds = true
        layer?.borderWidth = 0.5
        layer?.borderColor = NSColor.black.withAlphaComponent(0.25).cgColor
        toolTip = "Drag to move, scroll to resize, double-click to close"

        // A close button that appears while the pointer is over the pin.
        closeButton.image = NSImage(systemSymbolName: "xmark.circle.fill", accessibilityDescription: "Close pin")
        closeButton.symbolConfiguration = NSImage.SymbolConfiguration(pointSize: 16, weight: .semibold)
            .applying(.init(paletteColors: [.white, NSColor.black.withAlphaComponent(0.55)]))
        closeButton.isBordered = false
        closeButton.target = self
        closeButton.action = #selector(closeClicked)
        closeButton.frame = NSRect(x: 6, y: frame.height - 28, width: 22, height: 22)
        closeButton.autoresizingMask = [.maxXMargin, .minYMargin]
        closeButton.isHidden = true
        addSubview(closeButton)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        for area in trackingAreas { removeTrackingArea(area) }
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                                       owner: self, userInfo: nil))
    }

    override func mouseEntered(with event: NSEvent) { closeButton.isHidden = false }
    override func mouseExited(with event: NSEvent) { closeButton.isHidden = true }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override var acceptsFirstResponder: Bool { true }
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    override func mouseDown(with event: NSEvent) {
        if event.clickCount == 2 {
            onClose?()
        } else {
            window?.performDrag(with: event)
        }
    }

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 53 { onClose?() } else { super.keyDown(with: event) }
    }

    override func scrollWheel(with event: NSEvent) {
        guard let window else { return }
        let step = event.hasPreciseScrollingDeltas ? 0.005 : 0.05
        let factor = 1 + event.scrollingDeltaY * step
        let current = window.frame
        let width = min(max(current.width * factor, 60), naturalSize.width * 4)
        let height = width * naturalSize.height / naturalSize.width
        // Keep the top-left corner where it is.
        window.setFrame(NSRect(x: current.minX, y: current.maxY - height, width: width, height: height), display: true)
        window.invalidateShadow()
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        let menu = NSMenu()
        menu.addItem(withTitle: "Copy", action: #selector(copyClicked), keyEquivalent: "").target = self

        let opacity = NSMenu()
        for percent in [100, 75, 50, 25] {
            let item = opacity.addItem(withTitle: "\(percent)%", action: #selector(setOpacity(_:)), keyEquivalent: "")
            item.target = self
            item.tag = percent
            item.state = Int(((window?.alphaValue ?? 1) * 100).rounded()) == percent ? .on : .off
        }
        let opacityItem = menu.addItem(withTitle: "Opacity", action: nil, keyEquivalent: "")
        opacityItem.submenu = opacity

        menu.addItem(withTitle: "Actual Size", action: #selector(actualSize), keyEquivalent: "").target = self
        menu.addItem(.separator())
        menu.addItem(withTitle: "Close", action: #selector(closeClicked), keyEquivalent: "").target = self
        return menu
    }

    @objc private func copyClicked() { onCopy?() }
    @objc private func closeClicked() { onClose?() }

    @objc private func setOpacity(_ sender: NSMenuItem) {
        window?.alphaValue = CGFloat(sender.tag) / 100
    }

    @objc private func actualSize() {
        guard let window else { return }
        let current = window.frame
        window.setFrame(NSRect(x: current.minX, y: current.maxY - naturalSize.height,
                               width: naturalSize.width, height: naturalSize.height), display: true)
        window.invalidateShadow()
    }
}
