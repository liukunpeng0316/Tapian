import AppKit

func arrowMark() -> Trial {
    var trial = Trial("箭头", "从起点拖到要指示的位置。点色块换色，⌘Z 撤销。")
    trial.toolbarIcon = "arrow.up.right"
    trial.toolbarOrder = 11
    trial.stroke = StrokeTool(usesInk: true) { ctx, points, _ in
        guard let a = points.first, let b = points.last, a != b else { return }
        let angle = atan2(b.y - a.y, b.x - a.x)
        let length = min(15, hypot(b.x - a.x, b.y - a.y) * 0.45)
        ctx.setLineWidth(3)
        ctx.setLineCap(.round)
        ctx.move(to: a)
        ctx.addLine(to: b)
        for delta in [-0.5, 0.5] {
            ctx.move(to: b)
            ctx.addLine(to: CGPoint(x: b.x - length * cos(angle + delta), y: b.y - length * sin(angle + delta)))
        }
        ctx.strokePath()
    }
    return trial
}
