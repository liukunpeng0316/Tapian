import AppKit
import Carbon.HIToolbox
import ScreenCaptureKit
import QuartzCore
import UniformTypeIdentifiers
import ImageIO

final class CapturePanel: NSPanel {
    override var canBecomeKey: Bool { true }

    private func handleTextCommand(_ event: NSEvent) -> Bool {
        guard event.type == .keyDown, event.modifierFlags.contains(.command), attachedSheet == nil,
              let selection = contentView as? SelectionView else { return false }
        return selection.handleTextShortcut(event)
    }

    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        handleTextCommand(event) || super.performKeyEquivalent(with: event)
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .rightMouseDown, attachedSheet == nil, let selection = contentView as? SelectionView {
            selection.cancelOperation(nil)
            return
        }
        if handleTextCommand(event) { return }
        super.sendEvent(event)
    }
}

private func writePNG(_ image: CGImage, to destination: CGImageDestination?) -> Bool {
    guard let destination else { return false }
    CGImageDestinationAddImage(destination, image, nil)
    return CGImageDestinationFinalize(destination)
}

func pngData(_ image: CGImage) -> Data? {
    let data = NSMutableData()
    guard writePNG(image, to: CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil)) else { return nil }
    return Data(referencing: data)
}

func savePNG(_ image: CGImage, to url: URL) throws {
    let files = FileManager.default
    let staging = try files.url(for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: url, create: true)
    defer { try? files.removeItem(at: staging) }
    let temp = staging.appendingPathComponent("capture.png")
    guard writePNG(image, to: CGImageDestinationCreateWithURL(temp as CFURL, UTType.png.identifier as CFString, 1, nil))
    else { throw CocoaError(.fileWriteUnknown) }
    if files.fileExists(atPath: url.path) {
        _ = try files.replaceItemAt(url, withItemAt: temp)
    } else {
        try files.moveItem(at: temp, to: url)
    }
}

// Draw hover help inside the full-screen capture panel so it shares its window level.
private final class ToolbarButton: NSButton {
    var onHover: ((ToolbarButton, Bool) -> Void)?

    func trackHover() {
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.inVisibleRect, .mouseEnteredAndExited, .activeAlways],
                                       owner: self, userInfo: nil))
    }

    override func mouseEntered(with event: NSEvent) {
        super.mouseEntered(with: event)
        onHover?(self, true)
    }

    override func mouseExited(with event: NSEvent) {
        super.mouseExited(with: event)
        onHover?(self, false)
    }
}

private final class ToolbarHelp: NSView {
    let label = NSTextField(wrappingLabelWithString: "")

    override init(frame: CGRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.backgroundColor = NSColor(white: 0.12, alpha: 0.97).cgColor
        layer?.cornerRadius = 6
        label.font = NSFont.systemFont(ofSize: 12, weight: .medium)
        label.textColor = .white
        addSubview(label)
    }

    required init?(coder: NSCoder) { fatalError() }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    func show(_ text: String, above button: CGRect, toolbar: CGRect, in bounds: CGRect) {
        label.stringValue = text
        let maxWidth = max(1, min(360, bounds.width - 32))
        let size = label.cell!.cellSize(forBounds: CGRect(x: 0, y: 0, width: maxWidth, height: .greatestFiniteMagnitude))
        let width = min(maxWidth, ceil(size.width)) + 16
        let height = ceil(size.height) + 10
        let x = min(max(8, button.midX - width / 2), bounds.maxX - width - 8)
        let above = toolbar.maxY + 6
        let y = above + height <= bounds.maxY - 4 ? above : max(4, toolbar.minY - height - 6)
        frame = CGRect(x: x, y: y, width: width, height: height)
        label.frame = self.bounds.insetBy(dx: 8, dy: 5)
        isHidden = false
    }
}

final class SelectionView: NSView, NSTextFieldDelegate {
    let image: CGImage
    private let shades = (0..<4).map { _ in CALayer() }
    private let outline = CALayer()
    private let horizontalHighlight = CALayer()
    private let verticalHighlight = CALayer()
    private let handles = SelectionView.handlePositions.map { _ in CALayer() }
    private let hint = CATextLayer()
    private lazy var toolbar = NSStackView()
    private var toolbarReady = false
    private var selectedTool: Trial?
    private var colorPicker: Trial?
    private var ink = InkColor.presets[0].ink
    private weak var inkButton: NSButton?
    private var paletteRows: [NSStackView] = []
    private var preview: StrokePreview?
    private var textDraft: TextDraft?
    private var drawing = false
    private var modeButtons: [NSButton] = []
    private weak var undoButton: NSButton?
    private var hoverHelp: ToolbarHelp?
    private weak var hoveredButton: ToolbarButton?

    private func hover(_ button: ToolbarButton, entered: Bool) {
        if !entered {
            if hoveredButton === button { hideHoverHelp() }
            return
        }
        guard !toolbar.isHidden, window?.attachedSheet == nil,
              let help = button.accessibilityHelp() else { return }
        if drag == nil && !drawing { showPointer(.arrow) }
        if hoverHelp == nil {
            let helpView = ToolbarHelp(frame: .zero)
            addSubview(helpView, positioned: .above, relativeTo: toolbar)
            hoverHelp = helpView
        }
        hoveredButton = button
        let text = button === undoButton && !button.isEnabled ? help + "（暂无标注）" : help
        hoverHelp?.show(text, above: convert(button.bounds, from: button), toolbar: toolbar.frame, in: bounds)
    }

    private func hideHoverHelp() {
        hoverHelp?.isHidden = true
        hoveredButton = nil
    }


    private var toolbarColumns: Int { max(1, Int((bounds.width - 26) / 32)) }

    private func prepareButton(_ button: ToolbarButton, title: String, help: String, height: CGFloat) {
        button.isBordered = false
        button.setAccessibilityLabel(title)
        button.setAccessibilityHelp(help)
        button.onHover = { [weak self] in self?.hover($0, entered: $1) }
        button.trackHover()
        button.widthAnchor.constraint(equalToConstant: 30).isActive = true
        button.heightAnchor.constraint(equalToConstant: height).isActive = true
    }

    private func iconButton(_ title: String, icon: String, action: Selector) -> ToolbarButton {
        let button = ToolbarButton(title: title, target: self, action: action)
        if let image = NSImage(systemSymbolName: icon, accessibilityDescription: title) {
            button.image = image
            button.imagePosition = .imageOnly
        } else {
            button.title = String(title.prefix(2))
        }
        return button
    }

    private func configureToolbar() {
        toolbar.orientation = .vertical
        toolbar.alignment = .leading
        toolbar.spacing = 2
        toolbar.edgeInsets = NSEdgeInsets(top: 4, left: 5, bottom: 4, right: 5)
        toolbar.wantsLayer = true
        toolbar.appearance = NSAppearance(named: .darkAqua)
        toolbar.layer?.cornerRadius = 8
        toolbar.layer?.backgroundColor = NSColor(white: 0.15, alpha: 0.97).cgColor

        let columns = toolbarColumns
        var count = 0
        var row = NSStackView()
        @discardableResult
        func add(_ title: String, _ icon: String, _ help: String, _ action: Selector) -> NSButton {
            if count % columns == 0 {
                row = NSStackView()
                row.orientation = .horizontal
                row.spacing = 2
                toolbar.addArrangedSubview(row)
            }
            let button = iconButton(title, icon: icon, action: action)
            prepareButton(button, title: title, help: help, height: 28)
            button.wantsLayer = true
            button.layer?.cornerRadius = 5
            row.addArrangedSubview(button)
            count += 1
            return button
        }

        let pointer = add("调整选区", "cursorarrow", "调整选区 · 拖动移动，方向键微调", #selector(adjustSelection))
        modeButtons.append(pointer)
        for tool in trials.sorted(by: { $0.toolbarOrder < $1.toolbarOrder }) {
            guard let icon = tool.toolbarIcon else { continue }
            let button = add(tool.title, icon, tool.title + " · " + tool.help, #selector(runTool(_:)))
            button.identifier = NSUserInterfaceItemIdentifier(tool.id)
            if tool.stroke != nil || tool.textInput != nil || tool.pointAction != nil { modeButtons.append(button) }
        }
        if trials.contains(where: { $0.usesColorPalette }) {
            inkButton = add("标注颜色", "circle.fill", "", #selector(togglePalette))
            setInk(ink)
        }
        undoButton = add("撤销", "arrow.uturn.backward", "撤销 · 移除最后一笔标注（⌘Z）", #selector(undoStroke))
        add("贴图", "pin", "贴图 · 将选区钉在桌面上（P）", #selector(pinSelection))
        add("保存", "square.and.arrow.down", "保存 · 将选区存为 PNG 文件", #selector(saveSelection))
        add("取消", "xmark", "取消 · 退出本次截图（右键或 Esc）", #selector(cancelOperation(_:)))
        add("复制", "checkmark", "复制 · 将选区复制到剪贴板（回车或 ⌘C）", #selector(copySelection)).contentTintColor = .systemGreen
        updateModeButtons()
        toolbar.setFrameSize(toolbar.fittingSize)
        toolbar.isHidden = true
        addSubview(toolbar)
    }

    private func updateModeButtons() {
        for button in modeButtons {
            let selected = button.identifier?.rawValue == selectedTool?.id
            button.layer?.backgroundColor = selected ? NSColor.systemBlue.cgColor : nil
            button.setAccessibilityValue(selected ? 1 : 0)
        }
    }

    private func swatch(_ ink: InkColor) -> NSImage {
        NSImage(size: NSSize(width: 18, height: 18), flipped: false) { _ in
            let circle = NSBezierPath(ovalIn: NSRect(x: 1, y: 1, width: 16, height: 16))
            ink.color.setFill()
            circle.fill()
            NSColor.lightGray.setStroke()
            circle.stroke()
            return true
        }
    }

    func setInk(_ value: InkColor) {
        ink = value
        inkButton?.image = swatch(value)
        inkButton?.setAccessibilityHelp("标注颜色 · 当前 " + value.hex + "，点击打开色板")
    }

    @objc private func togglePalette() {
        guard finishTextInput(commit: true) else { return }
        setPaletteVisible(paletteRows.isEmpty)
        placeToolbar()
        updatePointerAtMouse()
    }

    private func setPaletteVisible(_ visible: Bool) {
        let isOpen = !paletteRows.isEmpty
        guard toolbarReady, inkButton != nil, visible != isOpen else { return }
        if visible {
            let columns = toolbarColumns
            var count = 0
            func add(_ button: ToolbarButton, title: String, help: String) {
                if count % columns == 0 {
                    let row = NSStackView()
                    row.orientation = .horizontal
                    row.spacing = 2
                    toolbar.addArrangedSubview(row)
                    paletteRows.append(row)
                }
                prepareButton(button, title: title, help: help, height: 24)
                paletteRows.last?.addArrangedSubview(button)
                count += 1
            }
            for (index, preset) in InkColor.presets.enumerated() {
                let button = ToolbarButton(image: swatch(preset.ink), target: self, action: #selector(chooseInk(_:)))
                button.tag = index
                add(button, title: preset.name, help: preset.name + " · " + preset.ink.hex)
            }
            for picker in trials {
                guard let icon = picker.colorPickerIcon else { continue }
                let button = iconButton(picker.title, icon: icon, action: #selector(beginColorPick(_:)))
                button.identifier = NSUserInterfaceItemIdentifier(picker.id)
                add(button, title: picker.title, help: picker.title + " · " + picker.help)
            }
        } else {
            for row in paletteRows {
                toolbar.removeArrangedSubview(row)
                row.removeFromSuperview()
            }
            paletteRows.removeAll()
        }
        toolbar.setFrameSize(toolbar.fittingSize)
    }

    @objc private func chooseInk(_ button: NSButton) {
        guard finishTextInput(commit: true) else { return }
        setInk(InkColor.presets[button.tag].ink)
        setPaletteVisible(false)
        placeToolbar()
        window?.makeFirstResponder(self)
        updatePointerAtMouse()
    }

    @objc private func beginColorPick(_ sender: NSButton) {
        let id = sender.identifier?.rawValue
        guard let picker = trials.first(where: { $0.id == id && $0.colorPickerIcon != nil }) else { return }
        guard finishTextInput(commit: true) else { return }
        setPaletteVisible(false)
        setColorPicker(picker)
    }

    func resumeAfterPick() {
        if colorPicker != nil { setColorPicker(nil) }
    }

    private func setColorPicker(_ picker: Trial?) {
        colorPicker = picker
        let picking = picker != nil
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for shade in shades { shade.isHidden = picking }
        hint.isHidden = picking
        preview?.isHidden = picking
        updateOverlay()
        CATransaction.commit()
        placeToolbar()
        window?.makeFirstResponder(self)
        updatePointerAtMouse()
    }

    @objc private func adjustSelection() { selectTool(nil) }
    func selectTool(_ trial: Trial?) {
        guard finishTextInput(commit: true) else { return }
        selectedTool = trial
        setPaletteVisible(false)
        updateModeButtons()
        updateOverlay()
        placeToolbar()
        window?.makeFirstResponder(self)
        updatePointerAtMouse()
    }

    @objc private func runTool(_ sender: NSButton) {
        guard let tool = trials.first(where: { $0.id == sender.identifier?.rawValue }) else { return }
        if tool.stroke != nil || tool.textInput != nil || tool.pointAction != nil {
            selectTool(selectedTool?.id == tool.id ? nil : tool)
        } else {
            guard finishTextInput(commit: true) else { return }
            tool.selectionAction?(self)
        }
    }

    @objc private func undoStroke() {
        guard finishTextInput(commit: true) else { return }
        guard let preview, !preview.strokes.isEmpty else { return }
        drawing = false
        preview.invalidateInk(preview.strokes.removeLast().inkBounds)
        undoButton?.isEnabled = !preview.strokes.isEmpty
    }

    func setSelection(_ rect: CGRect) {
        guard finishTextInput(commit: true) else { return }
        selection = rect.intersection(bounds)
        updateOverlay()
        placeToolbar()
        updatePointerAtMouse()
    }

    func copyText(_ text: String, finish: Bool = true) {
        let board = NSPasteboard.general
        board.clearContents()
        guard board.setString(text, forType: .string) else { showMessage("复制失败，请再试一次。"); return }
        if finish { cancelOperation(nil) }
    }

    func showMessage(_ message: String) {
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = message
        alert.beginSheetModal(for: window)
    }

    private func placeToolbar() {
        hideHoverHelp()
        guard colorPicker == nil, !selection.isEmpty else {
            if toolbarReady { toolbar.isHidden = true }
            return
        }
        if !toolbarReady { configureToolbar(); toolbarReady = true }
        undoButton?.isEnabled = preview?.strokes.isEmpty == false
        let size = toolbar.frame.size
        let gap: CGFloat = 8
        let below = selection.minY - gap - size.height
        let above = selection.maxY + gap
        var y = below >= gap ? below : above
        if y + size.height > bounds.maxY - gap { y = selection.minY + gap }
        let x = min(max(gap, selection.maxX - size.width), bounds.maxX - size.width - gap)
        toolbar.setFrameOrigin(CGPoint(x: x, y: min(max(gap, y), bounds.maxY - size.height - gap)))
        toolbar.isHidden = false
    }

    private enum Border { case low, high }
    private enum Drag: Equatable {
        case create
        case move
        case resize(horizontal: Border?, vertical: Border?)
    }
    private static let edgeGrab: CGFloat = 8
    private static let handlePositions: [(x: Border?, y: Border?)] = [
        (.low, .low), (nil, .low), (.high, .low), (.low, nil), (.high, nil),
        (.low, .high), (nil, .high), (.high, .high)
    ]
    private static let frameBlue = NSColor(srgbRed: 0.23, green: 0.61, blue: 1, alpha: 1).cgColor
    private static let highlightBlue = NSColor(srgbRed: 0.62, green: 0.87, blue: 1, alpha: 1).cgColor
    private var highlightedDrag: Drag?
    private var drag: Drag?
    private var anchor = CGPoint.zero
    private var original = CGRect.zero
    private(set) var selection = CGRect.zero
    var recognitionRunning = false
    var finished: ((CGImage?, Bool, CGRect) -> Void)?
    override var acceptsFirstResponder: Bool { true }
    init(frame: CGRect, image: CGImage) {
        self.image = image
        super.init(frame: frame)
        let canvas = CALayer()
        canvas.contents = image
        canvas.contentsGravity = .resize
        layer = canvas
        wantsLayer = true
        for shade in shades {
            shade.backgroundColor = NSColor.black.withAlphaComponent(0.45).cgColor
            canvas.addSublayer(shade)
        }
        canvas.addSublayer(outline)
        horizontalHighlight.name = "selection-horizontal-highlight"
        verticalHighlight.name = "selection-vertical-highlight"
        for edge in [horizontalHighlight, verticalHighlight] {
            edge.backgroundColor = Self.highlightBlue
            canvas.addSublayer(edge)
        }
        for handle in handles {
            canvas.addSublayer(handle)
        }
        hint.font = NSFont.systemFont(ofSize: 15, weight: .medium)
        hint.fontSize = 15
        hint.foregroundColor = NSColor.white.cgColor
        hint.backgroundColor = NSColor.black.withAlphaComponent(0.78).cgColor
        hint.contentsScale = CGFloat(image.width) / frame.width
        canvas.addSublayer(hint)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [
            .inVisibleRect, .activeInKeyWindow, .mouseMoved, .mouseEnteredAndExited, .cursorUpdate
        ], owner: self, userInfo: nil))
        updateOverlay()
    }
    required init?(coder: NSCoder) { fatalError() }
    private func border(at value: CGFloat, from low: CGFloat, to high: CGFloat) -> Border? {
        // Keep the middle of even a narrow selection available for moving.
        let innerMargin = min(Self.edgeGrab, (high - low) / 4)
        if value <= low + innerMargin { return .low }
        if value >= high - innerMargin { return .high }
        return nil
    }

    private func operation(at p: CGPoint) -> Drag {
        let box = selection
        guard !box.isEmpty, box.insetBy(dx: -Self.edgeGrab, dy: -Self.edgeGrab).contains(p) else { return .create }
        let x = border(at: p.x, from: box.minX, to: box.maxX)
        let y = border(at: p.y, from: box.minY, to: box.maxY)
        return x == nil && y == nil ? .move : .resize(horizontal: x, vertical: y)
    }

    private static let horizontalResizeCursor: NSCursor = {
        if #available(macOS 15.0, *) { return .columnResize }
        return .resizeLeftRight
    }()
    private static let verticalResizeCursor: NSCursor = {
        if #available(macOS 15.0, *) { return .rowResize }
        return .resizeUpDown
    }()
    private static let risingResizeCursor: NSCursor = {
        if #available(macOS 15.0, *) { return .frameResize(position: .bottomLeft, directions: .all) }
        return diagonalCursor(rising: true)
    }()
    private static let fallingResizeCursor: NSCursor = {
        if #available(macOS 15.0, *) { return .frameResize(position: .topLeft, directions: .all) }
        return diagonalCursor(rising: false)
    }()

    private static func diagonalCursor(rising: Bool) -> NSCursor {
        let size = CGSize(width: 24, height: 24)
        let image = NSImage(size: size, flipped: false) { _ in
            func point(_ x: CGFloat, _ y: CGFloat) -> CGPoint { CGPoint(x: x, y: rising ? y : size.height - y) }
            let arrow = NSBezierPath()
            arrow.move(to: point(5, 5))
            arrow.line(to: point(19, 19))
            arrow.move(to: point(5, 11))
            arrow.line(to: point(5, 5))
            arrow.line(to: point(11, 5))
            arrow.move(to: point(13, 19))
            arrow.line(to: point(19, 19))
            arrow.line(to: point(19, 13))
            arrow.lineCapStyle = .round
            arrow.lineJoinStyle = .round
            arrow.lineWidth = 4
            NSColor.white.setStroke()
            arrow.stroke()
            arrow.lineWidth = 2
            NSColor.black.setStroke()
            arrow.stroke()
            return true
        }
        return NSCursor(image: image, hotSpot: CGPoint(x: 12, y: 12))
    }

    private func showPointer(_ cursor: NSCursor, highlighting adjustment: Drag? = nil, force: Bool = false) {
        if force || NSCursor.current !== cursor { cursor.set() }
        highlight(adjustment)
    }

    private func isOverToolbar(_ point: CGPoint) -> Bool {
        toolbarReady && !toolbar.isHidden && toolbar.frame.contains(point)
    }

    private func updatePointer(at point: CGPoint, force: Bool = false) {
        guard window?.attachedSheet == nil else { return }
        let cursor: NSCursor
        let adjustment: Drag?
        if let drag {
            adjustment = drag
        } else if !bounds.contains(point) || isOverToolbar(point) {
            showPointer(.arrow, force: force)
            return
        } else if colorPicker != nil {
            showPointer(.crosshair, force: force)
            return
        } else if textDraft?.field.frame.contains(point) == true || textTool(at: point) != nil {
            showPointer(.iBeam, force: force)
            return
        } else if drawing || selectedTool?.pointAction != nil || strokeTool(at: point) != nil {
            adjustment = nil
        } else {
            adjustment = operation(at: point)
        }
        switch adjustment {
        case .move: cursor = drag == nil ? .openHand : .closedHand
        case let .resize(horizontal, vertical):
            if let horizontal, let vertical {
                cursor = horizontal == vertical ? Self.risingResizeCursor : Self.fallingResizeCursor
            } else {
                cursor = horizontal != nil ? Self.horizontalResizeCursor : Self.verticalResizeCursor
            }
        case .create, nil: cursor = .crosshair
        }
        showPointer(cursor, highlighting: adjustment == .create ? nil : adjustment, force: force)
    }

    private func updatePointerAtMouse() {
        guard let window, window.isKeyWindow else { return }
        updatePointer(at: convert(window.mouseLocationOutsideOfEventStream, from: nil))
    }

    override func mouseMoved(with event: NSEvent) {
        updatePointer(at: convert(event.locationInWindow, from: nil))
    }
    override func mouseEntered(with event: NSEvent) { mouseMoved(with: event) }
    override func mouseExited(with event: NSEvent) {
        if drag == nil { highlight(nil) }
    }
    override func cursorUpdate(with event: NSEvent) {
        updatePointer(at: convert(event.locationInWindow, from: nil), force: true)
    }

    private func highlight(_ adjustment: Drag?) {
        guard highlightedDrag != adjustment else { return }
        highlightedDrag = adjustment
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layoutSelectionBorder()
        CATransaction.commit()
    }

    private func layoutSelectionBorder() {
        let visible = colorPicker == nil && !selection.isEmpty
        let box = visible ? selection : .zero
        let separation = min(box.width, box.height) / 2
        outline.isHidden = !visible
        outline.frame = box
        outline.borderWidth = min(2, separation / 2)
        outline.borderColor = highlightedDrag == .move ? Self.highlightBlue : Self.frameBlue

        var x: Border?
        var y: Border?
        if case let .resize(horizontal, vertical) = highlightedDrag {
            x = horizontal
            y = vertical
        }
        let width = min(2, box.width), height = min(2, box.height)
        verticalHighlight.isHidden = !visible || x == nil
        verticalHighlight.frame = CGRect(x: x == .high ? box.maxX - width : box.minX,
                                         y: box.minY, width: width, height: box.height)
        horizontalHighlight.isHidden = !visible || y == nil
        horizontalHighlight.frame = CGRect(x: box.minX, y: y == .high ? box.maxY - height : box.minY,
                                           width: box.width, height: height)

        for (handle, position) in zip(handles, Self.handlePositions) {
            let active = (x != nil || y != nil) && x == position.x && y == position.y
            let size = min(active ? 10 : 7, max(3, separation - 1))
            let cx = position.x == .low ? box.minX : position.x == .high ? box.maxX : box.midX
            let cy = position.y == .low ? box.minY : position.y == .high ? box.maxY : box.midY
            handle.frame = CGRect(x: cx - size / 2, y: cy - size / 2, width: size, height: size)
            handle.backgroundColor = active ? Self.highlightBlue : Self.frameBlue
            handle.cornerRadius = min(2, size / 2)
            handle.isHidden = !visible || (!active && separation < 4)
        }
    }

    private func updateOverlay() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        defer { CATransaction.commit() }
        let box = selection.isEmpty ? CGRect.zero : selection
        let hasSelection = !box.isEmpty
        // Four solid rectangles leave the selection clear without allocating a full-screen mask.
        shades[0].frame = CGRect(x: 0, y: 0, width: bounds.width, height: box.minY)
        shades[1].frame = CGRect(x: 0, y: box.maxY, width: bounds.width, height: bounds.height - box.maxY)
        shades[2].frame = CGRect(x: 0, y: box.minY, width: box.minX, height: box.height)
        shades[3].frame = CGRect(x: box.maxX, y: box.minY, width: bounds.width - box.maxX, height: box.height)
        preview?.frame = box
        preview?.needsDisplay = true
        layoutSelectionBorder()
        let text: String
        if textDraft?.overflows == true {
            text = "这行文字超出选区宽度 · 请缩短后确认，或按 Esc 取消输入"
        } else if selectedTool?.pointAction != nil {
            text = "点击目标位置 · 右键或 Esc 取消"
        } else if selectedTool?.textInput != nil {
            text = "点击选区输入文字  ·  回车确认  ·  Esc 取消输入"
        } else {
            text = hasSelection ? "拖框内移动  ·  拖边角调整  ·  回车复制  ·  P 贴图  ·  右键或 Esc 取消" : "拖动框选  ·  右键或 Esc 取消"
        }
        if hint.string as? String != text {
            hint.string = text
            let size = hint.preferredFrameSize()
            hint.frame = CGRect(x: 22, y: 20, width: ceil(size.width) + 2, height: ceil(size.height))
        }
    }

    private func strokeTool(at point: CGPoint) -> StrokeTool? {
        selection.contains(point) ? selectedTool?.stroke : nil
    }

    private func textTool(at point: CGPoint) -> TextAnnotationTool? {
        selection.contains(point) ? selectedTool?.textInput : nil
    }

    private func appendStroke(_ stroke: Stroke) {
        if preview == nil {
            let view = StrokePreview(frame: selection)
            addSubview(view, positioned: .below, relativeTo: toolbar)
            preview = view
        }
        preview?.strokes.append(stroke)
        preview?.invalidateInk(stroke.inkBounds)
        undoButton?.isEnabled = true
    }

    private struct TextDraft {
        let field: NSTextField
        let tool: TextAnnotationTool
        let clip: CGRect
        let anchor: CGPoint
        let color: NSColor
        var overflows = false

        func singleLine(_ value: String) -> String {
            guard value.contains(where: \.isNewline) else { return value }
            return value.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline).joined(separator: " ")
        }
    }

    private func layoutTextInput(_ draft: TextDraft, text: String) -> Bool {
        let box = draft.clip, font = draft.tool.font
        let height = ceil(font.ascender - font.descender) + 8
        let requiredWidth = ceil((text as NSString).size(withAttributes: [.font: font]).width) + 6
        let x = min(max(draft.anchor.x - 3, box.minX), box.maxX - min(box.width, max(12, requiredWidth)))
        let y = min(max(draft.anchor.y - height / 2, box.minY), box.maxY - height)
        let width = min(box.maxX - x, max(140, requiredWidth))
        var frame = CGRect(x: x, y: y, width: width, height: height)
        if toolbarReady, !toolbar.isHidden, toolbar.frame.intersects(frame) {
            let roomAbove = toolbar.frame.maxY + 4
            let roomBelow = toolbar.frame.minY - height - 4
            if roomAbove + height <= box.maxY {
                frame.origin.y = roomAbove
            } else if roomBelow >= box.minY {
                frame.origin.y = roomBelow
            }
        }
        if draft.field.frame != frame { draft.field.frame = frame }
        let overflows = requiredWidth > box.width
        if draft.overflows != overflows {
            textDraft?.overflows = overflows
            draft.field.layer?.borderColor = (overflows ? NSColor.systemRed : .systemBlue).cgColor
            draft.field.setAccessibilityHelp(overflows ? "这行文字超出选区宽度，请缩短后确认" : nil)
            updateOverlay()
        }
        return !overflows
    }

    private func beginTextInput(_ tool: TextAnnotationTool, at point: CGPoint) {
        let font = tool.font
        guard selection.width >= 24, selection.height >= ceil(font.ascender - font.descender) + 8, let window else {
            NSSound.beep()
            return
        }
        let field = NSTextField(frame: .zero)
        field.font = font
        field.usesSingleLineMode = true
        field.cell?.isScrollable = true
        field.focusRingType = .none
        field.isBordered = false
        field.isBezeled = false
        field.isEditable = true
        field.isSelectable = true
        field.drawsBackground = true
        field.setAccessibilityLabel("输入标注文字")
        let color = ink.color
        let luma = 0.2126 * color.redComponent + 0.7152 * color.greenComponent + 0.0722 * color.blueComponent
        field.backgroundColor = NSColor(white: luma > 0.54 ? 0.12 : 1, alpha: 1)
        field.textColor = color
        field.wantsLayer = true
        field.layer?.borderColor = NSColor.systemBlue.cgColor
        field.layer?.borderWidth = 1
        field.layer?.cornerRadius = 4
        let draft = TextDraft(field: field, tool: tool, clip: selection, anchor: point, color: color)
        textDraft = draft
        _ = layoutTextInput(draft, text: "")
        field.delegate = self
        addSubview(field, positioned: .below, relativeTo: toolbar)
        if window.makeFirstResponder(field), let editor = field.currentEditor() as? NSTextView {
            editor.insertionPointColor = color
            editor.allowsUndo = true
        }
    }

    func handleTextShortcut(_ event: NSEvent) -> Bool {
        guard let field = textDraft?.field, let editor = field.currentEditor() as? NSTextView,
              window?.firstResponder === editor else { return false }
        let modifiers = event.modifierFlags.intersection([.command, .shift, .option, .control])
        let key = event.charactersIgnoringModifiers?.lowercased()
        if modifiers == [.command, .shift], key == "z" {
            editor.undoManager?.redo()
            return true
        }
        guard modifiers == .command else { return false }
        switch key {
        case "a": editor.selectAll(nil)
        case "c": editor.copy(nil)
        case "x": editor.cut(nil)
        case "v": editor.pasteAsPlainText(nil)
        case "z": editor.undoManager?.undo()
        default: return false
        }
        return true
    }

    func controlTextDidChange(_ notification: Notification) {
        guard let draft = textDraft, let field = notification.object as? NSTextField, field === draft.field else { return }
        _ = layoutTextInput(draft, text: draft.singleLine(field.currentEditor()?.string ?? field.stringValue))
    }

    func control(_ control: NSControl, textShouldEndEditing editor: NSText) -> Bool {
        guard let draft = textDraft, control === draft.field else { return true }
        let text = draft.singleLine(editor.string)
        return layoutTextInput(draft, text: text) || text.trimmingCharacters(in: .whitespaces).isEmpty
    }

    @discardableResult private func finishTextInput(commit: Bool, restoreFocus: Bool = true) -> Bool {
        guard let draft = textDraft else { return true }
        let editor = draft.field.currentEditor() as? NSTextView
        if commit, let editor, editor.hasMarkedText() { editor.unmarkText() }
        let value = editor?.string ?? draft.field.stringValue
        let text = draft.singleLine(value)
        let hasText = !text.trimmingCharacters(in: .whitespaces).isEmpty
        if commit, hasText, !layoutTextInput(draft, text: text) {
            NSSound.beep()
            return false
        }
        let clearWarning = textDraft?.overflows == true
        textDraft = nil
        draft.field.delegate = nil
        if restoreFocus { window?.makeFirstResponder(self) }
        draft.field.removeFromSuperview()
        if clearWarning { updateOverlay() }
        if commit && hasText {
            let font = draft.tool.font, frame = draft.field.frame
            let baseline = CGPoint(x: frame.minX + 3, y: frame.midY - (font.ascender + font.descender) / 2)
            appendStroke(draft.tool.makeStroke(text, draft.clip, baseline, draft.color))
        }
        return true
    }

    func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        guard control === textDraft?.field else { return false }
        switch commandSelector {
        case #selector(NSResponder.insertNewline(_:)),
             #selector(NSResponder.insertTab(_:)),
             #selector(NSResponder.insertBacktab(_:)):
            if textView.hasMarkedText() { return true }
            finishTextInput(commit: true)
        case #selector(NSResponder.cancelOperation(_:)):
            finishTextInput(commit: false)
        default:
            return false
        }
        updatePointerAtMouse()
        return true
    }

    func controlTextDidEndEditing(_ notification: Notification) {
        guard let field = notification.object as? NSTextField, field === textDraft?.field else { return }
        finishTextInput(commit: true, restoreFocus: false)
    }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        if let picker = colorPicker {
            picker.pointAction?(self, point)
            resumeAfterPick()
            return
        }
        guard !isOverToolbar(point) else { return }
        guard finishTextInput(commit: true) else { return }
        hideHoverHelp()
        if toolbarReady { toolbar.isHidden = true }
        anchor = point
        if let pick = selectedTool?.pointAction {
            pick(self, anchor)
            selectTool(nil)
            return
        }
        if let tool = textTool(at: anchor) {
            placeToolbar()
            beginTextInput(tool, at: anchor)
            updatePointer(at: anchor)
            return
        }
        if let trial = selectedTool, let tool = strokeTool(at: anchor) {
            let number = tool.sampling == .point ? (preview?.strokes.last(where: { $0.toolID == trial.id })?.number ?? 0) + 1 : 0
            let stroke = Stroke(toolID: trial.id, tool: tool, clip: selection, number: number, origin: anchor,
                                ink: tool.usesInk ? ink.color.cgColor : nil)
            appendStroke(stroke)
            drawing = true
            updatePointer(at: anchor)
            return
        }
        original = selection
        drag = operation(at: anchor)
        updatePointer(at: anchor)
        if case .create = drag {
            preview?.removeFromSuperview()
            preview = nil
        }
        mouseDragged(with: event)
    }

    override func mouseDragged(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        if drawing, let preview, let last = preview.strokes.indices.last {
            let damage = preview.strokes[last].extend(to: point)
            preview.invalidateInk(damage)
            return
        }
        guard let drag else { return }
        let dx = point.x - anchor.x, dy = point.y - anchor.y
        switch drag {
        case .create:
            selection = CGRect(origin: anchor, size: CGSize(width: dx, height: dy)).standardized.intersection(bounds)
        case .move:
            let x = min(max(original.minX + dx, bounds.minX), bounds.maxX - original.width)
            let y = min(max(original.minY + dy, bounds.minY), bounds.maxY - original.height)
            selection = CGRect(origin: CGPoint(x: x, y: y), size: original.size)
        case let .resize(horizontal, vertical):
            func resized(_ side: Border?, _ low: CGFloat, _ high: CGFloat,
                         by delta: CGFloat, within limits: ClosedRange<CGFloat>) -> ClosedRange<CGFloat> {
                let minimum = min(1, high - low)
                switch side {
                case .low: return min(max(low + delta, limits.lowerBound), high - minimum)...high
                case .high: return low...max(min(high + delta, limits.upperBound), low + minimum)
                case nil: return low...high
                }
            }
            let x = resized(horizontal, original.minX, original.maxX, by: dx, within: bounds.minX...bounds.maxX)
            let y = resized(vertical, original.minY, original.maxY, by: dy, within: bounds.minY...bounds.maxY)
            selection = CGRect(x: x.lowerBound, y: y.lowerBound,
                               width: x.upperBound - x.lowerBound, height: y.upperBound - y.lowerBound)
        }
        updateOverlay()
    }

    override func mouseUp(with event: NSEvent) {
        mouseDragged(with: event)
        drag = nil
        drawing = false
        placeToolbar()
        updatePointer(at: convert(event.locationInWindow, from: nil))
    }
    override func cancelOperation(_ sender: Any?) {
        if colorPicker != nil { resumeAfterPick(); return }
        finishTextInput(commit: false)
        finished?(nil, false, .zero)
    }

    override func keyDown(with e: NSEvent) {
        if e.keyCode == 53 { cancelOperation(nil); return }
        if let picker = colorPicker {
            _ = picker.keyAction?(self, e)
            return
        }
        if e.modifierFlags.contains(.command), e.charactersIgnoringModifiers == "z" { undoStroke(); return }
        for trial in trials where trial.colorPickerIcon == nil && trial.keyAction?(self, e) == true { return }
        let pin = e.charactersIgnoringModifiers?.lowercased() == "p"
        let copy = e.keyCode == 36 || e.keyCode == 76 || (e.modifierFlags.contains(.command) && e.charactersIgnoringModifiers == "c")
        if pin { pinSelection() } else if copy { copySelection() }
    }
    @objc private func copySelection() { finishSelection(pin: false) }
    @objc private func pinSelection() { finishSelection(pin: true) }

    @objc private func saveSelection() {
        guard !selection.isEmpty, let panel = window else { return }
        guard finishTextInput(commit: true) else { return }
        panel.orderOut(nil)
        let dialog = NSSavePanel()
        dialog.allowedContentTypes = [.png]
        dialog.nameFieldStringValue = "拓片.png"
        if dialog.runModal() == .OK, let url = dialog.url {
            do {
                guard let output = selectionImage() else { throw CocoaError(.fileWriteUnknown) }
                try savePNG(output, to: url)
                finished?(nil, false, .zero)
                return
            } catch { NSAlert(error: error).runModal() }
        }
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(self)
    }

    func selectionImage(forPin: Bool = false) -> CGImage? {
        let box = selection
        guard !box.isEmpty else { return nil }
        let sx = CGFloat(image.width) / bounds.width, sy = CGFloat(image.height) / bounds.height
        let r = snap_selection(UInt32(image.width), UInt32(image.height), box.minX*sx, (bounds.maxY-box.maxY)*sy,
                               box.maxX*sx, (bounds.maxY-box.minY)*sy)
        let area = CGRect(x: Int(r.x), y: Int(r.y), width: Int(r.width), height: Int(r.height))
        let fullFrame = r.width == image.width && r.height == image.height
        guard let region = fullFrame ? image : image.cropping(to: area) else { return nil }
        let strokes = preview?.strokes ?? []
        // Transient exports can use a slice. A long-lived small pin must release its source frame.
        if strokes.isEmpty && (!forPin || fullFrame) { return region }
        guard let ctx = CGContext(data: nil, width: region.width, height: region.height, bitsPerComponent: 8,
                                  bytesPerRow: 0, space: image.colorSpace ?? CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue | CGBitmapInfo.byteOrder32Little.rawValue) else { return nil }
        ctx.setBlendMode(.copy)
        ctx.draw(region, in: CGRect(origin: .zero, size: area.size))
        ctx.setBlendMode(.normal)
        ctx.translateBy(x: -CGFloat(r.x), y: -CGFloat(image.height - Int(r.y) - Int(r.height)))
        ctx.scaleBy(x: sx, y: sy)
        for stroke in strokes { stroke.draw(in: ctx) }
        return ctx.makeImage()
    }

    private func finishSelection(pin: Bool) {
        guard !selection.isEmpty else { return }
        guard finishTextInput(commit: true) else { return }
        let box = selection
        guard let output = selectionImage(forPin: pin), let window else { NSSound.beep(); return }
        finished?(output, pin, window.convertToScreen(convert(box, to: nil)))
    }
}

final class PinView: NSImageView {
    override func scrollWheel(with event: NSEvent) {
        for trial in trials where trial.pinScroll != nil {
            if trial.pinScroll?(self, event) == true { return }
        }
        super.scrollWheel(with: event)
    }

    override func mouseDown(with event: NSEvent) {
        if event.clickCount == 2 { window?.close() } else { window?.performDrag(with: event) }
    }
    override func rightMouseDown(with event: NSEvent) { window?.close() }
}

private struct CaptureShortcut: Codable {
    let code: UInt32
    let modifiers: UInt32
    let label: String
    static let standard = Self(code: UInt32(kVK_ANSI_S), modifiers: UInt32(controlKey | optionKey), label: "⌃⌥S")
    private static let preference = "captureShortcut"
    static var saved: Self {
        guard let data = UserDefaults.standard.data(forKey: preference),
              let value = try? JSONDecoder().decode(Self.self, from: data) else { return standard }
        return value
    }
    func save() {
        UserDefaults.standard.set(try? JSONEncoder().encode(self), forKey: Self.preference)
    }

    private init(code: UInt32, modifiers: UInt32, label: String) {
        self.code = code
        self.modifiers = modifiers
        self.label = label
    }

    init?(event: NSEvent) {
        let flags = event.modifierFlags
        let functions = [kVK_F1,kVK_F2,kVK_F3,kVK_F4,kVK_F5,kVK_F6,kVK_F7,kVK_F8,kVK_F9,kVK_F10,
                         kVK_F11,kVK_F12,kVK_F13,kVK_F14,kVK_F15,kVK_F16,kVK_F17,kVK_F18,kVK_F19,kVK_F20]
        var key: String
        if let index = functions.firstIndex(of: Int(event.keyCode)) {
            key = "F" + String(index + 1)
        } else {
            guard !flags.intersection([.control, .option, .command]).isEmpty else { return nil }
            let names: [UInt16:String] = [49:"空格",36:"回车",48:"Tab",51:"⌫",123:"←",124:"→",125:"↓",126:"↑"]
            guard let name = names[event.keyCode] ?? event.characters(byApplyingModifiers: [])?.uppercased(),
                  !name.isEmpty, name.rangeOfCharacter(from: .controlCharacters) == nil else { return nil }
            key = name
        }
        var mask: UInt32 = 0
        var prefix = ""
        let mapping: [(NSEvent.ModifierFlags, Int, String)] = [(.control,controlKey,"⌃"), (.option,optionKey,"⌥"),
                                                               (.shift,shiftKey,"⇧"), (.command,cmdKey,"⌘")]
        for (flag, bit, symbol) in mapping where flags.contains(flag) {
            mask |= UInt32(bit)
            prefix += symbol
        }
        self.init(code: UInt32(event.keyCode), modifiers: mask, label: prefix + key)
    }
}

final class App: NSObject, NSApplicationDelegate, NSWindowDelegate {
    var item: NSStatusItem!
    private lazy var menu = NSMenu()
    private lazy var updateCheck = UpdateCheck()
    @objc private func runTrial(_ sender: NSMenuItem) {
        trials.first(where: { $0.id == sender.representedObject as? String })?.menuAction?(self)
    }

    private var hotkey: EventHotKeyRef?
    private lazy var shortcut = CaptureShortcut.saved
    private var configuringShortcut = false
    private var captureItem: NSMenuItem!
    var overlay: CapturePanel?
    var pins: [NSWindow] = []
    private var sessions: [Process] = []
    private var monitorProcess: Process?
    private var monitorWindow: MemoryMonitor?
    private var selecting: Process?
    private var parentWatch: DispatchSourceProcess?
    private let captureArgument = "--capture-display"
    func applicationDidFinishLaunching(_ notification: Notification) {
        let args = CommandLine.arguments
        if args.count == 3, args[1] == "--trial" {
            guard let action = trials.first(where: { $0.id == args[2] })?.childAction else {
                NSApp.terminate(nil)
                return
            }
            watchParent()
            action(self)
            return
        }
        if args == [args[0], "--memory-monitor"] {
            watchParent()
            monitorWindow = MemoryMonitor(parentPID: getppid())
            monitorWindow?.show()
            return
        }
        if args.count == 3, args[1] == captureArgument, let displayID = UInt32(args[2]) {
            watchParent()
            capture(displayID)
            return
        }
        item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        item.button?.image = NSImage(systemSymbolName: "viewfinder", accessibilityDescription: "拓片")
        item.button?.toolTip = "拓片 · 点击截图，右键打开菜单"
        item.button?.target = self
        item.button?.action = #selector(statusItemClicked(_:))
        item.button?.sendAction(on: [.leftMouseUp, .rightMouseUp])
        var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        let handler = InstallEventHandler(GetApplicationEventTarget(), { _, _, context in
            guard let context else { return OSStatus(eventNotHandledErr) }
            Unmanaged<App>.fromOpaque(context).takeUnretainedValue().begin()
            return noErr
        }, 1, &spec, Unmanaged.passUnretained(self).toOpaque(), nil)
        if handler == noErr {
            _ = activateShortcut(shortcut)
        }
    }

    private func configureMenu() {
        captureItem = menu.addItem(withTitle: "截取鼠标所在屏幕", action: #selector(begin), keyEquivalent: "")
        captureItem.target = self
        for tool in trials where tool.menuAction != nil {
            let item = menu.addItem(withTitle: tool.title, action: #selector(runTrial(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = tool.id
        }
        menu.addItem(withTitle: "设置截图快捷键…", action: #selector(configureShortcut), keyEquivalent: "").target = self
        menu.addItem(withTitle: "内存占用记录…", action: #selector(showMemoryMonitor), keyEquivalent: "").target = self
        menu.addItem(.separator())
        menu.addItem(withTitle: "检查更新…", action: #selector(checkForUpdates(_:)), keyEquivalent: "").target = self
        menu.addItem(withTitle: "退出拓片", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q")
        updateShortcutTitle()
    }

    @objc private func checkForUpdates(_ item: NSMenuItem) { updateCheck.check(item) }

    private func updateShortcutTitle() {
        let state = hotkey == nil ? "，不可用" : ""
        captureItem.title = "截取鼠标所在屏幕（\(shortcut.label)\(state)）"
    }

    private func activateShortcut(_ next: CaptureShortcut) -> Bool {
        if hotkey != nil && shortcut.code == next.code && shortcut.modifiers == next.modifiers { return true }
        var newRef: EventHotKeyRef?
        let id = EventHotKeyID(signature: 0x534E4150, id: next.modifiers << 8 | next.code)
        guard RegisterEventHotKey(next.code, next.modifiers, id, GetApplicationEventTarget(),
                                  OptionBits(kEventHotKeyExclusive), &newRef) == noErr else { return false }
        if let hotkey { UnregisterEventHotKey(hotkey) }
        hotkey = newRef
        shortcut = next
        return true
    }

    @objc private func configureShortcut() {
        guard !configuringShortcut else { return }
        configuringShortcut = true
        defer { configuringShortcut = false }
        NSApp.activate(ignoringOtherApps: true)
        let dialog = NSAlert()
        dialog.messageText = "设置截图快捷键"
        dialog.informativeText = "当前为 " + shortcut.label + "。按下新组合键即可保存，请包含 ⌘、⌥ 或 ⌃，也可以单独使用功能键。"
        dialog.addButton(withTitle: "取消")
        dialog.addButton(withTitle: "恢复默认 ⌃⌥S")
        func apply(_ next: CaptureShortcut) -> Bool {
            guard activateShortcut(next) else {
                dialog.informativeText = "系统无法注册这个组合键，可能已被占用。请尝试其他组合。"
                return false
            }
            next.save()
            updateShortcutTitle()
            return true
        }
        let monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            guard event.window === dialog.window, !event.isARepeat else { return event }
            if event.keyCode == 53 { NSApp.abortModal(); return nil }
            if event.keyCode == 36 || event.keyCode == 48, event.modifierFlags.intersection([.command,.option,.control]).isEmpty { return event }
            guard let next = CaptureShortcut(event: event) else { NSSound.beep(); return nil }
            if apply(next) { NSApp.stopModal(withCode: .OK) }
            return nil
        }
        defer { if let monitor { NSEvent.removeMonitor(monitor) } }
        while dialog.runModal() == .alertSecondButtonReturn {
            if apply(.standard) { break }
        }
    }
    func launchTrial(_ id: String) {
        guard let executable = Bundle.main.executableURL else { return }
        let child = Process()
        child.executableURL = executable
        child.arguments = ["--trial", id]
        do { try child.run() } catch { alert(error.localizedDescription) }
    }

    private func watchParent() {
        let parent = getppid()
        guard parent > 1 else { NSApp.terminate(nil); return }
        parentWatch = DispatchSource.makeProcessSource(identifier: parent, eventMask: .exit, queue: .main)
        parentWatch?.setEventHandler { NSApp.terminate(nil) }
        parentWatch?.resume()
    }

    @objc private func showMemoryMonitor() {
        if let process = monitorProcess, process.isRunning {
            NSRunningApplication(processIdentifier: process.processIdentifier)?.activate(options: [])
            return
        }
        guard let executable = Bundle.main.executableURL else { return }
        let process = Process()
        process.executableURL = executable
        process.arguments = ["--memory-monitor"]
        do {
            try process.run()
            monitorProcess = process
        } catch { alert("无法打开内存记录：" + error.localizedDescription) }
    }

    @objc private func statusItemClicked(_ sender: NSStatusBarButton) {
        let event = NSApp.currentEvent
        if event?.type == .rightMouseUp ||
            (event?.type == .leftMouseUp && event?.modifierFlags.contains(.control) == true) {
            if menu.numberOfItems == 0 { configureMenu() }
            menu.popUp(positioning: nil, at: CGPoint(x: sender.bounds.minX, y: sender.bounds.maxY),
                       in: sender)
        } else {
            begin()
        }
    }

    func alert(_ message: String) {
        let alert = NSAlert()
        alert.messageText = message
        NSApp.activate(ignoringOtherApps: true)
        alert.runModal()
    }
    @objc func begin() {
        guard !configuringShortcut, selecting == nil,
              let screen = NSScreen.screens.first(where: { $0.frame.contains(NSEvent.mouseLocation) }),
              let id = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber,
              let executable = Bundle.main.executableURL else { return }
        let child = Process()
        let ready = Pipe()
        child.executableURL = executable
        child.arguments = [captureArgument, id.stringValue]
        child.standardOutput = ready
        // A pinned window can stay open while the menu starts the next capture.
        ready.fileHandleForReading.readabilityHandler = { [weak self, weak child] handle in
            _ = handle.availableData
            handle.readabilityHandler = nil
            DispatchQueue.main.async {
                if self?.selecting === child { self?.selecting = nil }
            }
        }
        child.terminationHandler = { [weak self] child in
            DispatchQueue.main.async {
                self?.sessions.removeAll { $0 === child }
                if self?.selecting === child { self?.selecting = nil }
                if child.terminationReason == .uncaughtSignal {
                    self?.alert("截图进程意外退出，请重新截图。")
                }
            }
        }
        do {
            try child.run()
            sessions.append(child)
            selecting = child
            ready.fileHandleForWriting.closeFile()
        } catch {
            ready.fileHandleForReading.readabilityHandler = nil
            alert("无法启动截图：" + error.localizedDescription)
        }
    }

    func applicationWillTerminate(_ notification: Notification) {
        if let monitorProcess, monitorProcess.isRunning { monitorProcess.terminate() }
        for session in sessions where session.isRunning { session.terminate() }
    }

    private func capture(_ displayID: UInt32) {
        Task { @MainActor in
            defer { if overlay == nil { NSApp.terminate(nil) } }
            guard let screen = NSScreen.screens.first(where: {
                ($0.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber)?.uint32Value == displayID
            }) else { alert("显示器已断开，请重新截图。"); return }
            do {
                let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
                guard let display = content.displays.first(where: { $0.displayID == displayID }) else {
                    alert("显示器已断开，请重新截图。"); return
                }
                let config = SCStreamConfiguration()
                config.width = Int((screen.frame.width * screen.backingScaleFactor).rounded())
                config.height = Int((screen.frame.height * screen.backingScaleFactor).rounded())
                config.showsCursor = false
                config.pixelFormat = kCVPixelFormatType_32BGRA
                let filter = SCContentFilter(display: display, excludingWindows: [])
                let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
                show(image, screen: screen)
            } catch let error as NSError where error.domain == SCStreamErrorDomain
                        && error.code == SCStreamError.Code.userDeclined.rawValue {
                alert("macOS 拒绝了本次截屏。请在「系统设置 → 隐私与安全性 → 录屏与系统录音」中允许拓片，再退出并重新打开。若重启后仍然提示，请移除列表里的旧条目（可能显示为「拾屏」），用加号重新添加当前的「拓片.app」。")
            } catch { alert("截图失败：" + error.localizedDescription) }
        }
    }
    func show(_ image: CGImage, screen: NSScreen) {
        let panel = CapturePanel(contentRect: screen.frame, styleMask: .borderless, backing: .buffered, defer: false)
        panel.acceptsMouseMovedEvents = true
        panel.isReleasedWhenClosed = false
        panel.setFrame(screen.frame, display: false)
        panel.level = .screenSaver
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        let view = SelectionView(frame: CGRect(origin: .zero, size: screen.frame.size), image: image)
        view.finished = { [weak self] output, pin, frame in
            guard let self else { return }
            overlay?.contentView = nil
            overlay?.close()
            overlay = nil
            guard let output else { NSApp.terminate(nil); return }
            if pin {
                showPin(output, frame)
                FileHandle.standardOutput.write(Data([1]))
            } else {
                let pasteboard = NSPasteboard.general
                if let data = pngData(output) {
                    pasteboard.clearContents()
                    if !pasteboard.setData(data, forType: .png) { alert("复制到剪贴板失败。") }
                } else { alert("截图编码失败。") }
                NSApp.terminate(nil)
            }
        }
        panel.contentView = view
        panel.hidesOnDeactivate = false
        overlay = panel
        NSApp.activate(ignoringOtherApps: true)
        panel.makeKeyAndOrderFront(nil)
        panel.makeFirstResponder(view)
    }
    func showPin(_ image: CGImage, _ frame: CGRect) {
        let panel = NSPanel(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.level = .floating
        panel.hidesOnDeactivate = false
        panel.isReleasedWhenClosed = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.hasShadow = true
        let view = PinView(frame: CGRect(origin: .zero, size: frame.size))
        view.image = NSImage(cgImage: image, size: frame.size)
        view.imageScaling = .scaleAxesIndependently
        view.toolTip = "拖动移动，滚动缩放，Shift 滚动调整透明度，双击或右键关闭"
        panel.contentView = view
        panel.delegate = self
        pins.append(panel)
        panel.orderFrontRegardless()
    }
    func windowWillClose(_ notification: Notification) {
        pins.removeAll { $0 === notification.object as? NSWindow }
        if pins.isEmpty { DispatchQueue.main.async { NSApp.terminate(nil) } }
    }
}
#if SHIPING_REGRESSION
try runRegressionChecks()
#else
let app = NSApplication.shared
let delegate = App()
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
#endif
