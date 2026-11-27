import AppKit

func redactMark() -> Trial {
    var trial = Trial("实色遮挡", "拖出当前标注颜色的遮挡块。复制、贴图和保存时会覆盖原像素。")
    trial.toolbarIcon = "rectangle.fill"
    trial.toolbarOrder = 14
    trial.stroke = StrokeTool(usesInk: true) { ctx, points, _ in
        guard let a = points.first, let b = points.last else { return }
        ctx.fill(CGRect(x: a.x, y: a.y, width: b.x - a.x, height: b.y - a.y).standardized)
    }
    return trial
}
