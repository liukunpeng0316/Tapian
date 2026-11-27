import AppKit

func freehandMark() -> Trial {
    var trial = Trial("画笔", "按住鼠标用当前标注颜色自由圈画。⌘Z 撤销。")
    trial.toolbarIcon = "pencil"
    trial.toolbarOrder = 12
    trial.stroke = StrokeTool(sampling: .path, usesInk: true) { ctx, points, _ in
        guard let a = points.first else { return }
        ctx.fillEllipse(in: CGRect(x: a.x - 1.5, y: a.y - 1.5, width: 3, height: 3))
        ctx.setLineWidth(3)
        ctx.setLineJoin(.round)
        ctx.setLineCap(.round)
        ctx.addLines(between: points)
        ctx.strokePath()
    }
    return trial
}
