import AppKit

func pinZoom() -> Trial {
    var trial = Trial("贴图滚动缩放", "指向贴图滚动，以鼠标位置为中心缩放。")
    trial.pinScroll = { view, event in
        guard !event.modifierFlags.contains(.shift), let window = view.window,
              let original = view.image?.size, original.width > 0, original.height > 0 else { return false }
        let delta = event.scrollingDeltaY
        guard delta != 0 else { return false }
        let old = window.frame
        let change = min(1, max(-1, delta * (event.hasPreciseScrollingDeltas ? 0.008 : 0.1)))
        let scale = min(4, max(0.1, old.width / original.width * exp(change)))
        let ratio = scale * original.width / old.width
        let cursor = window.convertPoint(toScreen: event.locationInWindow)
        let origin = CGPoint(x: cursor.x + (old.minX - cursor.x) * ratio, y: cursor.y + (old.minY - cursor.y) * ratio)
        window.setFrame(CGRect(origin: origin, size: CGSize(width: original.width * scale, height: original.height * scale)), display: true)
        return true
    }
    return trial
}
