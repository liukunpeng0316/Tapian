import AppKit

func rectangleMark() -> Trial {
    var trial = Trial("矩形", "在选区内拖动，画出当前颜色的边框。点色块换色，⌘Z 撤销。")
    trial.toolbarIcon = "rectangle"
    trial.toolbarOrder = 10
    trial.stroke = StrokeTool(usesInk: true) { ctx, points, _ in
        guard let a = points.first, let b = points.last else { return }
        let box = CGRect(x: a.x, y: a.y, width: b.x - a.x, height: b.y - a.y).standardized
        ctx.setLineWidth(3)
        ctx.stroke(box)
    }
    return trial
}
