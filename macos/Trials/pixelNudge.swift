import AppKit

func pixelNudge() -> Trial {
    var trial = Trial("方向键微调选区", "方向键移动 1 个原图像素，按住 Shift 调整右边或上边。")
    trial.keyAction = { view, event in
        var box = view.selection
        guard !box.isEmpty, (123...126).contains(event.keyCode) else { return false }
        let px = view.bounds.width / CGFloat(view.image.width)
        let py = view.bounds.height / CGFloat(view.image.height)
        let dx = event.keyCode == 123 ? -px : (event.keyCode == 124 ? px : 0)
        let dy = event.keyCode == 125 ? -py : (event.keyCode == 126 ? py : 0)
        if event.modifierFlags.contains(.shift) {
            box.size.width = min(view.bounds.maxX - box.minX, max(px, box.width + dx))
            box.size.height = min(view.bounds.maxY - box.minY, max(py, box.height + dy))
        } else {
            box.origin.x = min(view.bounds.maxX - box.width, max(0, box.minX + dx))
            box.origin.y = min(view.bounds.maxY - box.height, max(0, box.minY + dy))
        }
        view.setSelection(box)
        return true
    }
    return trial
}
