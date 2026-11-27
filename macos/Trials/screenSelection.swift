import AppKit

func screenSelection() -> Trial {
    var trial = Trial("选取整屏", "截图时按 ⌘A 选中当前显示器。")
    trial.toolbarIcon = "rectangle.inset.filled"
    trial.toolbarOrder = 1
    trial.selectionAction = { $0.setSelection($0.bounds) }
    trial.keyAction = { view, event in
        guard event.modifierFlags.contains(.command), event.charactersIgnoringModifiers == "a" else { return false }
        view.setSelection(view.bounds)
        return true
    }
    return trial
}
