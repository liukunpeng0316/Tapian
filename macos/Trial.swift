import AppKit

// Each file in Trials provides one factory named after the file.
// No trial refers to another. The build script discovers the factories.
struct Trial {
    let id: String
    let title: String
    let help: String
    var toolbarIcon: String?
    var toolbarOrder = 0
    var colorPickerIcon: String?
    var pointAction: ((SelectionView, CGPoint) -> Void)?
    var childAction: ((App) -> Void)?
    var menuAction: ((App) -> Void)?
    var selectionAction: ((SelectionView) -> Void)?
    var keyAction: ((SelectionView, NSEvent) -> Bool)?
    var stroke: StrokeTool?
    var textInput: TextAnnotationTool?
    var pinScroll: ((PinView, NSEvent) -> Bool)?

    var usesColorPalette: Bool { stroke?.usesInk == true || textInput != nil || colorPickerIcon != nil }

    init(_ title: String, _ help: String, file: String = #filePath) {
        self.id = URL(fileURLWithPath: file).deletingPathExtension().lastPathComponent
        self.title = title
        self.help = help
    }

}

struct InkColor: Equatable {
    let red: UInt8
    let green: UInt8
    let blue: UInt8

    var hex: String { String(format: "#%02X%02X%02X", red, green, blue) }
    var color: NSColor {
        NSColor(srgbRed: CGFloat(red) / 255, green: CGFloat(green) / 255, blue: CGFloat(blue) / 255, alpha: 1)
    }

    static let presets: [(name: String, ink: InkColor)] = [
        ("红色", InkColor(red: 255, green: 59, blue: 48)),
        ("橙色", InkColor(red: 255, green: 149, blue: 0)),
        ("黄色", InkColor(red: 255, green: 214, blue: 10)),
        ("绿色", InkColor(red: 52, green: 199, blue: 89)),
        ("蓝色", InkColor(red: 0, green: 122, blue: 255)),
        ("紫色", InkColor(red: 175, green: 82, blue: 222)),
        ("白色", InkColor(red: 255, green: 255, blue: 255)),
        ("黑色", InkColor(red: 0, green: 0, blue: 0))
    ]
}

struct StrokeTool {
    enum Sampling { case endpoints, path, point }
    var sampling: Sampling = .endpoints
    var usesInk = false
    let draw: (CGContext, [CGPoint], Stroke) -> Void
}

struct TextAnnotationTool {
    let font: NSFont
    let makeStroke: (_ text: String, _ clip: CGRect, _ baseline: CGPoint, _ ink: NSColor) -> Stroke
}

struct Stroke {
    let toolID: String
    let tool: StrokeTool
    let clip: CGRect
    let number: Int
    let ink: CGColor?
    private(set) var points: [CGPoint]
    private(set) var inkBounds: CGRect
    private var pathChunks: [CGRect] = []
    private static let chunkSize = 64

    init(toolID: String, tool: StrokeTool, clip: CGRect, number: Int, origin: CGPoint,
         ink: CGColor? = nil, inkBounds: CGRect? = nil) {
        self.ink = ink
        self.toolID = toolID
        self.tool = tool
        self.clip = clip
        self.number = number
        points = [origin]
        let margin: CGFloat = tool.sampling == .point ? max(18, CGFloat(String(number).count * 6 + 5)) : 18
        self.inkBounds = inkBounds ?? CGRect(origin: origin, size: .zero).insetBy(dx: -margin, dy: -margin)
    }

    mutating func extend(to point: CGPoint) -> CGRect {
        guard let last = points.last, point != last, tool.sampling != .point else { return .null }
        if tool.sampling == .endpoints {
            if points.count == 1 { points.append(point) } else { points[1] = point }
            let old = inkBounds
            let first = points[0]
            inkBounds = CGRect(x: first.x, y: first.y, width: point.x - first.x, height: point.y - first.y)
                .standardized.insetBy(dx: -18, dy: -18)
            return old.union(inkBounds)
        }
        let damage = CGRect(x: last.x, y: last.y, width: point.x - last.x, height: point.y - last.y)
            .standardized.insetBy(dx: -4, dy: -4)
        let chunk = (points.count - 1) / Self.chunkSize
        if chunk == pathChunks.count { pathChunks.append(damage) } else { pathChunks[chunk] = pathChunks[chunk].union(damage) }
        points.append(point)
        inkBounds = inkBounds.union(damage)
        return damage
    }

    func draw(in context: CGContext, dirty: CGRect? = nil) {
        if let dirty, !dirty.intersects(inkBounds.intersection(clip)) { return }
        context.saveGState()
        defer { context.restoreGState() }
        context.clip(to: clip)
        if let ink {
            context.setStrokeColor(ink)
            context.setFillColor(ink)
        }
        guard pathChunks.count > 1 else {
            tool.draw(context, points, self)
            return
        }
        // Use identical overlapping segments for the preview and export. Changing
        // either endpoint of a rendered path can affect its antialiased edges.
        for (i, bounds) in pathChunks.enumerated() {
            if let dirty, !bounds.intersects(dirty) { continue }
            let start = i * Self.chunkSize
            let end = min(start + Self.chunkSize, points.count - 1)
            tool.draw(context, Array(points[start...end]), self)
        }
    }
}

final class StrokePreview: NSView {
    var strokes: [Stroke] = []
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
    func invalidateInk(_ rect: CGRect) {
        let local = rect.intersection(frame)
        if !local.isNull { setNeedsDisplay(local.offsetBy(dx: -frame.minX, dy: -frame.minY)) }
    }
    override func draw(_ dirtyRect: NSRect) {
        guard let context = NSGraphicsContext.current?.cgContext else { return }
        context.translateBy(x: -frame.minX, y: -frame.minY)
        let dirty = dirtyRect.offsetBy(dx: frame.minX, dy: frame.minY)
        for stroke in strokes { stroke.draw(in: context, dirty: dirty) }
    }
}

extension SelectionView {
    func recognize(_ title: String, emptyMessage: String, cancel: @escaping () -> Void, extract: @escaping (CGImage) throws -> String) {
        guard !recognitionRunning, let panel = window, panel.attachedSheet == nil, let pixels = selectionImage() else { return }
        recognitionRunning = true
        let progress = NSAlert()
        progress.messageText = title
        progress.addButton(withTitle: "取消")
        progress.beginSheetModal(for: panel) { response in
            if response == .alertFirstButtonReturn { cancel() }
        }
        let sheet = progress.window
        DispatchQueue.global(qos: .userInitiated).async {
            let result = Result { try extract(pixels) }
            DispatchQueue.main.async { [weak self, weak panel] in
                guard let self else { return }
                self.recognitionRunning = false
                guard let panel, panel.attachedSheet === sheet else { return }
                panel.endSheet(sheet, returnCode: .OK)
                sheet.orderOut(nil)
                switch result {
                case let .success(text) where !text.isEmpty: self.copyText(text)
                case .success: self.showMessage(emptyMessage)
                case let .failure(error): self.showMessage(error.localizedDescription)
                }
            }
        }
    }
}
