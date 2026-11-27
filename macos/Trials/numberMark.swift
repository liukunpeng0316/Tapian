import AppKit
import CoreText

private let numberFont = NSFont.boldSystemFont(ofSize: 14)
private let numberLuminanceSpace = CGColorSpace(name: CGColorSpace.linearGray)!

func numberMark() -> Trial {
    var trial = Trial("连续编号", "用当前标注颜色依次放置步骤编号。⌘Z 撤销。")
    trial.toolbarIcon = "1.circle"
    trial.toolbarOrder = 13
    trial.stroke = StrokeTool(sampling: .point, usesInk: true) { ctx, points, stroke in
        guard let p = points.first else { return }
        let gray = stroke.ink?.converted(to: numberLuminanceSpace, intent: .relativeColorimetric, options: nil)
        let luminance = gray?.components?.first ?? 0
        // White retains at least 3:1 contrast up to a relative luminance of 0.30.
        let attributes: [NSAttributedString.Key: Any] = [
            .font: numberFont,
            .foregroundColor: luminance <= 0.30 ? NSColor.white : NSColor.black
        ]
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: String(stroke.number), attributes: attributes))
        let bounds = CTLineGetBoundsWithOptions(line, .useGlyphPathBounds)
        let radius = max(11, bounds.width / 2 + 4)
        ctx.fillEllipse(in: CGRect(x: p.x - radius, y: p.y - radius, width: 2 * radius, height: 2 * radius))
        ctx.textMatrix = .identity
        ctx.textPosition = CGPoint(x: p.x - bounds.midX, y: p.y - bounds.midY)
        CTLineDraw(line, ctx)
    }
    return trial
}
