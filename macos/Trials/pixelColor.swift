import AppKit

func pixelColor() -> Trial {
    var trial = Trial("取色", "从完整画面点击取色。Esc 或右键返回，按 C 取色并复制 HEX。")
    trial.colorPickerIcon = "eyedropper"
    func sample(_ view: SelectionView, _ p: CGPoint) -> InkColor? {
        guard view.bounds.contains(p) else { return nil }
        let x = floor(p.x / view.bounds.width * CGFloat(view.image.width))
        let y = CGFloat(view.image.height - 1) - floor(p.y / view.bounds.height * CGFloat(view.image.height))
        guard let pixel = view.image.cropping(to: CGRect(x: x, y: y, width: 1, height: 1)),
              let rgb = CGColorSpace(name: CGColorSpace.sRGB),
              let ctx = CGContext(data: nil, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
                                  space: rgb, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue),
              let data = ctx.data else { return nil }
        ctx.draw(pixel, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        let bytes = data.assumingMemoryBound(to: UInt8.self)
        return InkColor(red: bytes[0], green: bytes[1], blue: bytes[2])
    }
    trial.pointAction = { view, point in
        guard let ink = sample(view, point) else { NSSound.beep(); return }
        view.setInk(ink)
    }
    trial.keyAction = { view, event in
        guard event.charactersIgnoringModifiers?.lowercased() == "c",
              event.modifierFlags.intersection([.command, .control, .option]).isEmpty,
              let window = view.window else { return false }
        guard let ink = sample(view, view.convert(window.mouseLocationOutsideOfEventStream, from: nil)) else {
            NSSound.beep()
            return true
        }
        view.setInk(ink)
        view.copyText(ink.hex, finish: false)
        view.resumeAfterPick()
        return true
    }
    return trial
}
