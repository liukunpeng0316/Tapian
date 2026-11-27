import AppKit

func pinOpacity() -> Trial {
    var trial = Trial("贴图透明度", "指向贴图，按住 Shift 滚动，在 20% 到 100% 之间调整。")
    trial.pinScroll = { view, event in
        guard event.modifierFlags.contains(.shift), let window = view.window else { return false }
        let delta = event.scrollingDeltaY != 0 ? event.scrollingDeltaY : event.scrollingDeltaX
        window.alphaValue = min(1, max(0.2, window.alphaValue + delta * (event.hasPreciseScrollingDeltas ? 0.005 : 0.08)))
        return true
    }
    return trial
}
