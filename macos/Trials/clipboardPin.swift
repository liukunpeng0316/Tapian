import AppKit

func clipboardPin() -> Trial {
    var trial = Trial("从剪贴板贴图", "复制一张图片，再从菜单栏打开贴图。双击或右键关闭。")
    let id = trial.id
    trial.menuAction = { $0.launchTrial(id) }
    trial.childAction = { app in
        guard let image = NSImage(pasteboard: .general),
              let pixels = image.cgImage(forProposedRect: nil, context: nil, hints: nil),
              let screen = NSScreen.screens.first(where: { $0.frame.contains(NSEvent.mouseLocation) }),
              image.size.width > 0, image.size.height > 0 else {
            app.alert("请先复制一张图片。")
            NSApp.terminate(nil)
            return
        }
        let visible = screen.visibleFrame
        let scale = min(1, visible.width * 0.8 / image.size.width, visible.height * 0.8 / image.size.height)
        let size = CGSize(width: image.size.width * scale, height: image.size.height * scale)
        let frame = CGRect(x: visible.midX - size.width / 2, y: visible.midY - size.height / 2,
                           width: size.width, height: size.height)
        app.showPin(pixels, frame)
    }
    return trial
}
