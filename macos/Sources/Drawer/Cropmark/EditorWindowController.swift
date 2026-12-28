import AppKit
import Combine
import SwiftUI
import UniformTypeIdentifiers

/// The current tool and color, shared by the floating palette and the canvas.
@MainActor
final class EditorModel: NSObject, ObservableObject {
    @Published var tool: Tool = Preferences.shared.defaultTool
    @Published var color: NSColor = .systemRed
    /// Remembered between editors.
    @Published var size: StrokeSize = StrokeSize(rawValue: UserDefaults.standard.integer(forKey: "annotationSize")) ?? .medium {
        didSet { UserDefaults.standard.set(size.rawValue, forKey: "annotationSize") }
    }

    func openColorPanel() {
        let panel = NSColorPanel.shared
        panel.showsAlpha = false
        panel.color = color
        panel.setTarget(self)
        panel.setAction(#selector(colorPanelChanged(_:)))
        panel.orderFront(nil)
    }

    @objc private func colorPanelChanged(_ sender: NSColorPanel) {
        color = sender.color
    }
}

/// The window that opens after a capture: actions in the toolbar (`EditorToolbar`), the
/// screenshot in the middle, and a floating glass palette of tools along the bottom.
///
/// In clip mode it edits an image from Clipmark's history: Update Clip sends the result back.
final class EditorWindowController: NSWindowController, NSWindowDelegate {
    var onClose: ((EditorWindowController) -> Void)?
    var onPin: ((CGImage, CGFloat) -> Void)?

    private let canvas: EditorCanvasView
    private let scrollView = NSScrollView()
    private let pixelScale: CGFloat
    private let undo = UndoManager()
    private let model = EditorModel()
    private var subscriptions: Set<AnyCancellable> = []
    private let bar: EditorBarModel
    private var toolbarView: NSView?
    private static let minHeight: CGFloat = 420

    /// A Clipmark image being edited: which clip, and what puts the finished picture back in it
    /// (it says whether that worked).
    struct ClipEdit {
        let id: Int64
        let update: (CGImage) -> Bool
    }
    private let clip: ClipEdit?
    var clipID: Int64? { clip?.id }

    /// changeCount at the last copy/save, to know whether closing would lose work.
    private var cleanChangeCount = 0
    private var closeConfirmed = false

    /// The palette capsule plus its margin; the hover label above it floats over the image.
    private let paletteHeight: CGFloat = 64
    private let zoomControl = NSSegmentedControl()
    private var palette: NSView?
    /// Split Rows' bar, while it's open (in the palette's place).
    private var splitBar: NSView?
    private var splitModel: SplitModel?

    init(image: CGImage, scale: CGFloat, clip: ClipEdit? = nil) {
        pixelScale = max(scale, 1)
        self.clip = clip
        bar = EditorBarModel(forClip: clip != nil)
        canvas = EditorCanvasView(image: image, pixelScale: pixelScale)

        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 900, height: 640),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        window.title = "Cropmark — \(clip == nil ? "" : "editing a clip, ")\(image.width) × \(image.height) px"
        window.isReleasedWhenClosed = false
        window.titlebarAppearsTransparent = true // the header draws the background
        super.init(window: window)
        window.delegate = self

        buildContent(in: window)
        bindModel()
        watchUndo()
        updateMinWidth()
        sizeWindow(window, imagePixels: NSSize(width: image.width, height: image.height))
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    func present() {
        if let window { DockPresence.track(window) } // in the Dock and ⌘Tab while open
        NSApp.comeForward()
        window?.makeKeyAndOrderFront(nil)
        window?.layoutIfNeeded()
        refit()
        window?.makeFirstResponder(canvas)
    }

    private var hasUnsavedChanges: Bool { canvas.changeCount != cleanChangeCount }

    // MARK: - Layout

    private func buildContent(in window: NSWindow) {
        canvas.reservedBottom = paletteHeight
        canvas.tool = model.tool
        canvas.onToolChangedByKey = { [weak self] tool in self?.model.tool = tool }
        canvas.size = model.size
        canvas.onSizeChangedByKey = { [weak self] size in self?.model.size = size }
        canvas.onEscape = { [weak self] in self?.window?.performClose(nil) }
        canvas.onSplitKey = { [weak self] send in send ? self?.sendSplit() : self?.cancelSplit() }
        canvas.onZoomChanged = { [weak self] percent in
            self?.zoomControl.setLabel("\(Int(percent.rounded()))%", forSegment: 1)
        }

        scrollView.documentView = canvas
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.drawsBackground = true
        scrollView.backgroundColor = .underPageBackgroundColor
        scrollView.automaticallyAdjustsContentInsets = false // it starts below the header

        let header = HeaderView()
        let toolbar = makeToolbar()

        let palette = PaletteHostingView(rootView: ToolPalette(model: model))
        self.palette = palette

        let content = NSView()
        for view in [scrollView, palette, header, toolbar] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            content.addSubview(view)
        }
        window.contentView = content
        let titleBottom = (window.contentLayoutGuide as? NSLayoutGuide)?.topAnchor ?? content.safeAreaLayoutGuide.topAnchor
        NSLayoutConstraint.activate([
            header.topAnchor.constraint(equalTo: content.topAnchor),
            header.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            header.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            header.bottomAnchor.constraint(equalTo: toolbar.bottomAnchor),
            toolbar.topAnchor.constraint(equalTo: titleBottom),
            toolbar.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            toolbar.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            toolbar.heightAnchor.constraint(equalToConstant: EditorToolbar.height),
            scrollView.topAnchor.constraint(equalTo: header.bottomAnchor),
            scrollView.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: content.bottomAnchor),
            palette.centerXAnchor.constraint(equalTo: content.centerXAnchor),
            palette.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -14),
        ])
    }

    private func bindModel() {
        model.$tool.dropFirst()
            .sink { [weak self] tool in
                MainActor.assumeIsolated {
                    self?.canvas.tool = tool
                    self?.window?.makeFirstResponder(self?.canvas)
                }
            }
            .store(in: &subscriptions)
        model.$size.dropFirst()
            .sink { [weak self] size in
                MainActor.assumeIsolated {
                    self?.canvas.size = size
                    self?.window?.makeFirstResponder(self?.canvas)
                }
            }
            .store(in: &subscriptions)
        model.$color.dropFirst()
            .sink { [weak self] color in
                MainActor.assumeIsolated { self?.canvas.color = color }
            }
            .store(in: &subscriptions)
        // A new accent in Settings → Appearance repaints the selection outline (the toolbar and
        // palette watch it themselves).
        Preferences.shared.$accent.dropFirst()
            .sink { [weak self] _ in
                MainActor.assumeIsolated { self?.canvas.needsDisplay = true }
            }
            .store(in: &subscriptions)
    }

    /// Opens at the screenshot's natural size, shrunk to fit the screen if needed.
    private func sizeWindow(_ window: NSWindow, imagePixels: NSSize) {
        let screen = NSScreen.underMouse ?? NSScreen.main
        let visible = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
        let padding: CGFloat = 40
        let header = window.frame.height - window.contentLayoutRect.height + EditorToolbar.height
        let natural = NSSize(width: imagePixels.width / pixelScale + padding,
                             height: imagePixels.height / pixelScale + padding + paletteHeight + header)
        let size = NSSize(width: min(max(natural.width, window.minSize.width), visible.width * 0.9),
                          height: min(max(natural.height, window.minSize.height), visible.height * 0.85))
        window.setContentSize(size)
        let frame = window.frame
        window.setFrameOrigin(NSPoint(x: visible.midX - frame.width / 2, y: visible.midY - frame.height / 2))
    }

    private func refit() {
        canvas.fit(to: scrollView.contentSize)
    }

    func windowDidResize(_ notification: Notification) {
        refit()
    }

    // MARK: - Toolbar

    /// The toolbar's view. It sits at the top of the content, under the title, on a background
    /// that runs behind both (`HeaderView`). (A titlebar accessory would do that by itself, but
    /// macOS makes one no taller than the title bar.)
    private func makeToolbar() -> NSView {
        let view = NSHostingView(rootView: EditorToolbar(
            model: bar,
            zoomControl: makeZoomControl(),
            dragImage: { [weak self] in
                guard let self, let image = self.canvas.renderFinalImage() else { return nil }
                return (image, self.pixelScale)
            },
            onAction: { [weak self] in self?.act($0) },
            onWidthChange: { [weak self] in
                // Once this layout pass is over: it may resize the window.
                Task { @MainActor in self?.updateMinWidth() }
            }))
        view.safeAreaRegions = [] // the title above counts as one
        toolbarView = view
        return view
    }

    private func act(_ action: EditorToolbar.Action) {
        switch action {
        case .undo: undoClicked()
        case .redo: redoClicked()
        case .updateClip: updateClip()
        case .copy: copy(nil)
        case .save: saveDocument(nil)
        case .pin: pinClicked()
        case .copyText: copyTextClicked()
        case .splitRows: splitClicked()
        }
        if window?.isVisible == true { window?.makeFirstResponder(canvas) }
    }

    /// Undo and Redo in the bar follow the undo manager; both are off in Split Rows.
    private func watchUndo() {
        for name in [Notification.Name.NSUndoManagerDidCloseUndoGroup, .NSUndoManagerDidUndoChange, .NSUndoManagerDidRedoChange] {
            NotificationCenter.default.publisher(for: name, object: undo)
                .sink { [weak self] _ in MainActor.assumeIsolated { self?.updateUndoButtons() } }
                .store(in: &subscriptions)
        }
    }

    private func updateUndoButtons() {
        let on = splitModel == nil
        bar.canUndo = on && undo.canUndo
        bar.canRedo = on && undo.canRedo
        bar.undoTitle = undo.undoMenuItemTitle
        bar.redoTitle = undo.redoMenuItemTitle
    }

    /// The narrowest window that shows every button in full: the toolbar, or the tool palette
    /// with its margins, whichever is wider. Measured from the views, since their labels change.
    private var neededWidth: CGFloat {
        let margins: CGFloat = 2 * 14
        return max(toolbarView?.fittingSize.width ?? 0, (palette?.fittingSize.width ?? 0) + margins).rounded(.up)
    }

    /// Keeps the window at least `neededWidth` wide, widening it now if it's narrower (a new
    /// `minSize` alone only applies the next time it's resized).
    private func updateMinWidth() {
        guard let window else { return }
        let width = neededWidth
        window.minSize = NSSize(width: width, height: Self.minHeight)
        guard window.frame.width < width, !window.styleMask.contains(.fullScreen) else { return }
        var frame = window.frame
        frame.size.width = width
        if let visible = window.screen?.visibleFrame { frame.origin.x = max(visible.minX, min(frame.minX, visible.maxX - width)) }
        window.setFrame(frame, display: true)
    }

    /// The harness's `--width`: a window narrower than it may be, which then has to widen.
    func narrowForTesting(to width: CGFloat) {
        guard let window else { return }
        window.minSize = NSSize(width: 100, height: Self.minHeight)
        window.setFrame(NSRect(origin: window.frame.origin, size: NSSize(width: width, height: window.frame.height)), display: true)
        print("NARROWED \(Int(window.frame.width))")
        updateMinWidth()
        print("NEEDS \(Int(neededWidth)) (toolbar \(Int(toolbarView?.fittingSize.width ?? 0)), palette \(Int(palette?.fittingSize.width ?? 0))), NOW \(Int(window.frame.width)), BAR HEIGHT \(Int(toolbarView?.frame.height ?? 0))")
    }

    /// [−] [100% ▾] [+]: the middle segment opens zoom presets.
    private func makeZoomControl() -> NSSegmentedControl {
        zoomControl.segmentCount = 3
        zoomControl.trackingMode = .momentary
        zoomControl.setImage(NSImage(systemSymbolName: "minus.magnifyingglass", accessibilityDescription: "Zoom out"), forSegment: 0)
        zoomControl.setLabel("\(Int(canvas.zoomPercent.rounded()))%", forSegment: 1)
        zoomControl.setImage(NSImage(systemSymbolName: "plus.magnifyingglass", accessibilityDescription: "Zoom in"), forSegment: 2)
        zoomControl.setWidth(30, forSegment: 0)
        zoomControl.setWidth(58, forSegment: 1)
        zoomControl.setWidth(30, forSegment: 2)
        zoomControl.setToolTip("Zoom out (⌘−)", forSegment: 0)
        zoomControl.setToolTip("Zoom presets", forSegment: 1)
        zoomControl.setToolTip("Zoom in (⌘+)", forSegment: 2)
        zoomControl.target = self
        zoomControl.action = #selector(zoomSegmentClicked(_:))
        return zoomControl
    }

    @objc private func zoomSegmentClicked(_ sender: NSSegmentedControl) {
        switch sender.selectedSegment {
        case 0: canvas.zoomOut(nil)
        case 2: canvas.zoomIn(nil)
        default:
            let menu = NSMenu()
            func add(_ title: String, _ action: Selector, _ target: AnyObject, tag: Int = 0) {
                let item = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
                item.target = target
                item.tag = tag
            }
            add("Zoom to Fit", #selector(EditorCanvasView.zoomToFit(_:)), canvas)
            add("Actual Size", #selector(EditorCanvasView.zoomToActualSize(_:)), canvas)
            menu.addItem(.separator())
            for percent in [50, 100, 200, 400] {
                add("\(percent)%", #selector(zoomPreset(_:)), self, tag: percent)
            }
            let x = sender.width(forSegment: 0)
            menu.popUp(positioning: nil, at: NSPoint(x: x, y: sender.bounds.maxY + 4), in: sender)
        }
        window?.makeFirstResponder(canvas)
    }

    @objc private func zoomPreset(_ sender: NSMenuItem) {
        canvas.setZoom(percent: CGFloat(sender.tag))
    }

    /// For DebugHarness.
    func setZoomForTesting(_ percent: CGFloat) {
        canvas.setZoom(percent: percent)
    }

    // MARK: - Actions

    private func undoClicked() {
        canvas.commitText()
        if undo.canUndo { undo.undo() }
    }

    private func redoClicked() {
        canvas.commitText()
        if undo.canRedo { undo.redo() }
    }

    /// Puts the finished picture back in the clip and closes. If the clip can't take it (it was
    /// deleted meanwhile), the editor stays open, so the markup isn't lost.
    private func updateClip() {
        guard let clip, let image = canvas.renderFinalImage() else { return NSSound.beep() }
        guard clip.update(image) else { return }
        closeConfirmed = true
        window?.close()
    }

    func windowWillReturnUndoManager(_ window: NSWindow) -> UndoManager? {
        splitModel == nil ? undo : nil // the rows are cut from the image as it was
    }

    // MARK: - Split Rows

    private func splitClicked() {
        splitModel == nil ? startSplit() : cancelSplit()
    }

    /// Opens Split Rows on the finished screenshot: Cropmark finds the rows, the person
    /// adjusts them, and Send hands them to Clipmark.
    func startSplit() {
        guard splitModel == nil, clip == nil, let window else { return }
        guard let collections = SplitRowsBridge.collections() else {
            Toast.show("Clipmark is off", detail: "Turn it on in Drawer's Settings › General to keep table rows.", symbol: "info.circle.fill", duration: 3)
            return
        }
        guard let image = canvas.renderFinalImage() else { return }
        let model = SplitModel(image: image, plain: canvas.plainImage, name: SplitModel.defaultName(), collections: collections,
                               toCollection: Preferences.shared.rowsIntoCollection)
        model.objectWillChange
            .sink { [weak self] _ in MainActor.assumeIsolated { self?.canvas.needsDisplay = true } }
            .store(in: &subscriptions)
        splitModel = model
        canvas.split = model
        canvas.zoomToFit(nil)
        palette?.isHidden = true

        let bar = PaletteHostingView(rootView: SplitBar(model: model, onSend: { [weak self] in self?.sendSplit() },
                                                        onCancel: { [weak self] in self?.cancelSplit() }))
        bar.translatesAutoresizingMaskIntoConstraints = false
        window.contentView?.addSubview(bar)
        if let content = window.contentView {
            NSLayoutConstraint.activate([
                bar.centerXAnchor.constraint(equalTo: content.centerXAnchor),
                bar.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -14),
            ])
        }
        splitBar = bar
        updateUndoButtons()
        window.makeFirstResponder(canvas)
    }

    func cancelSplit() {
        guard splitModel != nil else { return }
        splitModel = nil
        canvas.split = nil
        splitBar?.removeFromSuperview()
        splitBar = nil
        palette?.isHidden = false
        updateUndoButtons()
        window?.makeFirstResponder(canvas)
    }

    /// Cuts the rows and reads their text off the main thread, then hands them to Clipmark.
    private func sendSplit() {
        guard let model = splitModel else { return }
        let job = model.job()
        let n = job.rowCount
        guard n > 0 else {
            Toast.show("No rows to send", symbol: "info.circle.fill")
            return
        }
        cancelSplit()
        Toast.show("Reading \(n) row\(n == 1 ? "" : "s")…", symbol: "text.viewfinder", duration: 3)
        Task.detached(priority: .userInitiated) {
            let batch = job.run(read: TextRecognizer.words(in:))
            await MainActor.run { SplitRowsBridge.deliver(batch) }
        }
    }

    /// The harness's `--debug-split`: opens straight into Split Rows; `into` adds to the
    /// newest collection, leaving out the first row.
    func startSplitForTesting(into: Bool) {
        startSplit()
        if into, let model = splitModel {
            model.into = model.collections.first?.id
            model.header = .skip
        }
    }

    private func copyTextClicked() {
        let image = canvas.plainImage
        Task { await CaptureController.copyText(in: image) }
    }

    private func pinClicked() {
        guard let image = canvas.renderFinalImage() else { return NSSound.beep() }
        onPin?(image, pixelScale)
        closeConfirmed = true
        window?.close()
    }

    @objc func copy(_ sender: Any?) {
        guard let image = canvas.renderFinalImage(), ImageExport.copyToClipboard(image, scale: pixelScale)
        else { return NSSound.beep() }
        cleanChangeCount = canvas.changeCount
        if Preferences.shared.closeEditorAfterCopy, clip == nil { // a clip still wants Update Clip
            Toast.show("Copied screenshot", symbol: "doc.on.doc.fill")
            closeConfirmed = true
            window?.close()
        } else {
            flashCopied()
        }
    }

    @objc func saveDocument(_ sender: Any?) {
        guard let window else { return }
        canvas.commitText()
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.png]
        panel.canCreateDirectories = true
        panel.directoryURL = Preferences.shared.saveFolder
        panel.nameFieldStringValue = ImageExport.defaultFileName()
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            MainActor.assumeIsolated { self?.write(to: url) }
        }
    }

    private func write(to url: URL) {
        guard let image = canvas.renderFinalImage(), let png = ImageExport.pngData(image, scale: pixelScale)
        else { return NSSound.beep() }
        do {
            try png.write(to: url, options: .atomic)
            cleanChangeCount = canvas.changeCount
        } catch {
            let alert = NSAlert(error: error)
            if let window { alert.beginSheetModal(for: window) } else { alert.runModal() }
        }
    }

    private func flashCopied() {
        bar.copied = true
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(1.2))
            self?.bar.copied = false
        }
    }

    // MARK: - Window

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        canvas.commitText()
        if closeConfirmed || !hasUnsavedChanges { return true }
        let alert = NSAlert()
        alert.messageText = clip == nil ? "Close without copying or saving?" : "Close without updating the clip?"
        alert.informativeText = clip == nil ? "Your markup on this screenshot will be lost."
            : "Your changes to this picture will be lost. The clip stays as it was."
        alert.addButton(withTitle: "Close")
        alert.addButton(withTitle: "Keep Editing")
        alert.beginSheetModal(for: sender) { [weak self] response in
            guard response == .alertFirstButtonReturn else { return }
            MainActor.assumeIsolated {
                self?.closeConfirmed = true
                self?.window?.close()
            }
        }
        return false
    }

    func windowWillClose(_ notification: Notification) {
        onClose?(self)
    }
}

/// The background of the title and the toolbar. Dragging it moves the window, as a title bar does.
private final class HeaderView: NSVisualEffectView {
    init() {
        super.init(frame: .zero)
        material = .titlebar
        blendingMode = .withinWindow
        let line = NSBox()
        line.boxType = .separator
        line.translatesAutoresizingMaskIntoConstraints = false
        addSubview(line)
        NSLayoutConstraint.activate([
            line.leadingAnchor.constraint(equalTo: leadingAnchor),
            line.trailingAnchor.constraint(equalTo: trailingAnchor),
            line.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
    }

    required init?(coder: NSCoder) { fatalError("init(coder:) is not used") }

    override func mouseDown(with event: NSEvent) {
        window?.performDrag(with: event)
    }
}

// MARK: - Floating tool palette

/// What the pointer is over in the palette, shown as a label above it.
private struct PaletteHint: Equatable {
    let title: String
    let key: String?
}

/// Tools grouped by what they do, then the annotation colors. Hovering anything
/// shows its name (and shortcut key) right away, above the palette.
private struct ToolPalette: View {
    @ObservedObject var model: EditorModel
    /// Redraws the palette when the accent changes in Settings.
    @ObservedObject private var prefs = Preferences.shared
    @State private var hint: PaletteHint?
    @State private var showSizes = false

    private let groups: [[Tool]] = [
        [.select],
        [.arrow, .line, .box, .oval, .pen, .highlight],
        [.text, .step],
        [.blur, .crop, .measure],
    ]

    var body: some View {
        VStack(spacing: 6) {
            hintLabel.frame(height: PaletteHostingView<Self>.labelHeight)
            palette
        }
        .tint(Brand.accent)
    }

    private var hintLabel: some View {
        ZStack {
            if let hint {
                HStack(spacing: 6) {
                    Text(hint.title).font(.system(size: 12, weight: .semibold))
                    if let key = hint.key { Keycap(label: key) }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 4)
                .glass(in: Capsule())
                .transition(.opacity)
            }
        }
        .animation(.easeOut(duration: 0.12), value: hint)
    }

    private var palette: some View {
        HStack(spacing: 4) {
            ForEach(groups.indices, id: \.self) { index in
                if index > 0 { separator }
                ForEach(groups[index], id: \.self) { tool in toolButton(tool) }
            }
            separator
            ForEach(Brand.palette.indices, id: \.self) { i in swatch(i) }
            customColorButton
            separator
            sizeButton
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .glass(in: Capsule())
        .shadow(color: .black.opacity(0.15), radius: 10, y: 3)
    }

    /// A dot in the current color and size; opens the size choices.
    private var sizeButton: some View {
        Button { showSizes.toggle() } label: {
            Circle()
                .fill(Color(nsColor: model.color))
                .overlay(Circle().stroke(Color.primary.opacity(0.3), lineWidth: 0.5))
                .frame(width: model.size.dot, height: model.size.dot)
                .frame(width: 30, height: 28)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("Size: \(model.size.title) ([ smaller, ] larger)")
        .accessibilityLabel("Size")
        .onHover { hover($0, PaletteHint(title: "Size: \(model.size.title)", key: "[  ]")) }
        .popover(isPresented: $showSizes, arrowEdge: .top) {
            VStack(alignment: .leading, spacing: 2) {
                ForEach(StrokeSize.allCases, id: \.self) { size in
                    Button {
                        model.size = size
                        showSizes = false
                    } label: {
                        HStack(spacing: 10) {
                            Circle()
                                .fill(Color(nsColor: model.color))
                                .frame(width: size.dot, height: size.dot)
                                .frame(width: 18)
                            Text(size.title)
                            Spacer()
                            if model.size == size {
                                Image(systemName: "checkmark").foregroundStyle(Brand.accent)
                            }
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(8)
            .frame(width: 190)
        }
    }

    private func hover(_ inside: Bool, _ value: PaletteHint) {
        if inside { hint = value } else if hint == value { hint = nil }
    }

    private var separator: some View {
        Divider().frame(height: 20).padding(.horizontal, 4)
    }

    private func toolButton(_ tool: Tool) -> some View {
        let selected = model.tool == tool
        return Button { model.tool = tool } label: {
            Image(systemName: tool.symbol)
                .font(.system(size: 14, weight: .medium))
                .frame(width: 30, height: 28)
                .foregroundStyle(selected ? Color.white : Color.primary)
                .background {
                    if selected {
                        RoundedRectangle(cornerRadius: 9, style: .continuous).fill(Brand.accent)
                    }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("\(tool.title) (\(tool.key.uppercased()))")
        .accessibilityLabel(tool.title)
        .onHover { hover($0, PaletteHint(title: tool.title, key: tool.key.uppercased())) }
    }

    private func swatch(_ index: Int) -> some View {
        let color = Brand.palette[index]
        let name = Brand.paletteNames[index]
        let selected = model.color == color
        return Button { model.color = color } label: {
            Circle()
                .fill(Color(nsColor: color))
                .frame(width: 16, height: 16)
                .overlay(Circle().stroke(Color.primary.opacity(0.25), lineWidth: 0.5))
                .padding(3)
                .overlay(Circle().stroke(selected ? Brand.accent : .clear, lineWidth: 2))
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .help(name)
        .accessibilityLabel(name)
        .onHover { hover($0, PaletteHint(title: name, key: nil)) }
    }

    /// A rainbow dot that opens the system color panel for any other color.
    private var customColorButton: some View {
        let custom = !Brand.palette.contains(model.color)
        return Button { model.openColorPanel() } label: {
            Circle()
                .fill(AngularGradient(colors: [.red, .yellow, .green, .cyan, .blue, .purple, .red], center: .center))
                .frame(width: 16, height: 16)
                .padding(3)
                .overlay(Circle().stroke(custom ? Brand.accent : .clear, lineWidth: 2))
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .help("Other color…")
        .accessibilityLabel("Other color")
        .onHover { hover($0, PaletteHint(title: "Other color…", key: nil)) }
    }
}

/// Hosts the palette. The hover label's strip at the top lets clicks through to the canvas.
final class PaletteHostingView<Content: View>: NSHostingView<Content> {
    static var labelHeight: CGFloat { 28 }

    override func hitTest(_ point: NSPoint) -> NSView? {
        let local = convert(point, from: superview)
        let fromTop = isFlipped ? local.y : bounds.height - local.y
        if fromTop < Self.labelHeight + 6 { return nil }
        return super.hitTest(point)
    }
}

/// The toolbar's Drag handle: drag it to drop the finished image into another app (Finder,
/// Slack, Mail…). It draws nothing; the bar's label shows through.
final class DragSourceView: NSView, NSDraggingSource {
    var imageProvider: (() -> (CGImage, CGFloat)?)?
    private var dragStarted = false

    /// Dragging it drags the image, never the window.
    override var mouseDownCanMoveWindow: Bool { false }

    override func resetCursorRects() {
        addCursorRect(bounds, cursor: .openHand)
    }

    override func mouseDown(with event: NSEvent) {
        dragStarted = false
    }

    override func mouseDragged(with event: NSEvent) {
        guard !dragStarted, let (image, scale) = imageProvider?(),
              let url = ImageExport.temporaryFile(image, scale: scale)
        else { return }
        dragStarted = true

        let longest: CGFloat = 160
        let ratio = min(1, longest / CGFloat(max(image.width, image.height)))
        let thumbSize = NSSize(width: CGFloat(image.width) * ratio, height: CGFloat(image.height) * ratio)
        let thumbnail = NSImage(cgImage: image, size: thumbSize)
        let location = convert(event.locationInWindow, from: nil)

        let item = NSDraggingItem(pasteboardWriter: url as NSURL)
        item.setDraggingFrame(NSRect(x: location.x - thumbSize.width / 2, y: location.y - thumbSize.height / 2,
                                     width: thumbSize.width, height: thumbSize.height), contents: thumbnail)
        beginDraggingSession(with: [item], event: event, source: self)
    }

    func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
        .copy
    }
}
