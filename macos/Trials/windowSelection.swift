import AppKit

func windowSelection() -> Trial {
    var trial = Trial("空格选取窗口", "截图时指向一个窗口并按空格，选中可见窗口的屏内范围。")
    trial.toolbarIcon = "macwindow"
    trial.toolbarOrder = 2
    let pick: (SelectionView, CGPoint) -> Void = { view, p in
        guard let panel = view.window, let desktop = NSScreen.screens.first else { return }
        let mouse = panel.convertPoint(toScreen: view.convert(p, to: nil))
        let quartzPoint = CGPoint(x: mouse.x, y: desktop.frame.maxY - mouse.y)
        let options: CGWindowListOption = [.optionOnScreenBelowWindow, .excludeDesktopElements]
        let list = CGWindowListCopyWindowInfo(options, CGWindowID(panel.windowNumber)) as? [[String: Any]] ?? []
        for info in list {
            guard info[kCGWindowLayer as String] as? Int == 0,
                  let data = info[kCGWindowBounds as String] as? NSDictionary,
                  let rect = CGRect(dictionaryRepresentation: data), rect.contains(quartzPoint) else { continue }
            let frame = CGRect(x: rect.minX, y: desktop.frame.maxY - rect.maxY, width: rect.width, height: rect.height)
            view.setSelection(view.convert(panel.convertFromScreen(frame), from: nil))
            return
        }
        NSSound.beep()
    }
    trial.pointAction = pick
    trial.keyAction = { view, event in
        guard event.keyCode == 49, let panel = view.window else { return false }
        pick(view, view.convert(panel.mouseLocationOutsideOfEventStream, from: nil))
        return true
    }
    return trial
}
