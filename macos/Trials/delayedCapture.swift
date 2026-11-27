import AppKit

func delayedCapture() -> Trial {
    var trial = Trial("延时 3 秒截图", "从菜单启动，三秒后截取鼠标所在屏幕。")
    trial.menuAction = { app in
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak app] in app?.begin() }
    }
    return trial
}
