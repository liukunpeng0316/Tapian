import AppKit
import CoreText

func textMark() -> Trial {
    var trial = Trial("文字", "在选区内点击，输入或粘贴单行文字。回车确认，Esc 取消输入，⌘Z 撤销。")
    trial.toolbarIcon = "textformat"
    trial.toolbarOrder = 14
    let font = NSFont.systemFont(ofSize: 18, weight: .medium)
    let toolID = trial.id
    trial.textInput = TextAnnotationTool(font: font) { text, clip, baseline, ink in
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: ink]
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: attributes))
        let bounds = CTLineGetBoundsWithOptions(line, [])
            .union(CTLineGetBoundsWithOptions(line, .useGlyphPathBounds))
            .insetBy(dx: -2, dy: -2)
            .offsetBy(dx: baseline.x, dy: baseline.y)
        let tool = StrokeTool(sampling: .point) { context, points, _ in
            context.textMatrix = .identity
            context.textPosition = points[0]
            CTLineDraw(line, context)
        }
        return Stroke(toolID: toolID, tool: tool, clip: clip, number: 0, origin: baseline, inkBounds: bounds)
    }
    return trial
}
