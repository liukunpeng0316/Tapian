import AppKit
import ImageIO
import QuartzCore

private func bitmap(_ size: Int) -> CGContext {
    CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: size * 4,
              space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
}

private func bytes(_ ctx: CGContext) -> Data {
    Data(bytes: ctx.data!, count: ctx.height * ctx.bytesPerRow)
}

private func checkPreview() {
    let tool = StrokeTool(sampling: .path) { ctx, points, _ in
        ctx.setLineWidth(3)
        ctx.setLineJoin(.round)
        ctx.setLineCap(.round)
        ctx.addLines(between: points)
        ctx.strokePath()
    }
    let box = CGRect(x: 0, y: 0, width: 256, height: 256)
    var stroke = Stroke(toolID: "test", tool: tool, clip: box, number: 0, origin: CGPoint(x: 0, y: 0))
    // Cross chunk boundaries, leave the viewport, then revisit the same tiles.
    for i in 0..<600 {
        _ = stroke.extend(to: CGPoint(x: i % 253, y: (i / 100) * 28 + i % 19))
    }
    let whole = bitmap(256), tiled = bitmap(256)
    for y in stride(from: 0, to: 256, by: 32) {
        for x in stride(from: 0, to: 256, by: 32) {
            let tile = CGRect(x: x, y: y, width: 32, height: 32)
            whole.saveGState()
            whole.clip(to: tile)
            stroke.draw(in: whole)
            whole.restoreGState()
            tiled.saveGState()
            tiled.clip(to: tile)
            stroke.draw(in: tiled, dirty: tile)
            tiled.restoreGState()
        }
    }
    precondition(bytes(whole) == bytes(tiled), "Partial preview must match full path rendering")
}

private func checkToolbar(image: CGImage) {
    for width in [360, 1280] {
        let frame = CGRect(x: 0, y: 0, width: width, height: 720)
        let panel = CapturePanel(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
        let view = SelectionView(frame: frame, image: image)
        panel.contentView = view
        precondition(view.subviews.isEmpty)
        view.setSelection(CGRect(x: 10, y: 0, width: 200, height: 120))
        let bar = view.subviews.compactMap { $0 as? NSStackView }.first!
        view.layoutSubtreeIfNeeded()
        precondition(view.bounds.contains(bar.frame) && bar.frame.minY > view.selection.maxY)
        let buttons = bar.arrangedSubviews.compactMap { $0 as? NSStackView }.flatMap {
            $0.arrangedSubviews.compactMap { $0 as? NSButton }
        }
        let tools = trials.filter { $0.toolbarIcon != nil }
        let paletteCount = trials.contains { $0.usesColorPalette } ? 1 : 0
        precondition(buttons.count == tools.count + 6 + paletteCount)
        for button in buttons {
            let point = view.convert(CGPoint(x: button.bounds.midX, y: button.bounds.midY), from: button)
            precondition(button.bounds.width >= 29 && view.hitTest(point) === button)
        }
        let movement = NSEvent.mouseEvent(with: .mouseMoved, location: .zero, modifierFlags: [], timestamp: 0,
                                          windowNumber: panel.windowNumber, context: nil, eventNumber: 0,
                                          clickCount: 0, pressure: 0)!
        var previous: NSButton?
        for button in buttons {
            precondition(button.trackingAreas.contains { $0.options.contains(.mouseEnteredAndExited) })
            button.mouseEntered(with: movement)
            previous?.mouseExited(with: movement)
            let bubble = view.subviews.first { $0.subviews.contains { $0 is NSTextField } }!
            let label = bubble.subviews.compactMap { $0 as? NSTextField }.first!
            precondition(!bubble.isHidden && label.stringValue.contains(button.accessibilityLabel()!))
            precondition(view.bounds.contains(bubble.frame) && !bar.frame.intersects(bubble.frame))
            precondition(bubble.hitTest(.zero) == nil)
            previous = button
        }
        previous?.mouseExited(with: movement)
        precondition(view.subviews.first { $0.subviews.contains { $0 is NSTextField } }!.isHidden)
        if let tool = tools.first(where: { $0.stroke != nil }),
           let button = buttons.first(where: { $0.identifier?.rawValue == tool.id }) {
            button.performClick(nil)
            precondition(button.accessibilityValue() as? Int == 1)
            button.performClick(nil)
            precondition(button.accessibilityValue() as? Int == 0)
        }
        var copied = false
        view.finished = { output, pin, _ in copied = output != nil && !pin }
        buttons.first { $0.accessibilityLabel() == "复制" }!.performClick(nil)
        precondition(copied)
    }
}

private func checkSelectionAdjustment() {
    let frame = CGRect(x: 0, y: 0, width: 320, height: 320)
    let source = bitmap(640)
    source.setFillColor(CGColor(gray: 0, alpha: 1))
    source.fill(CGRect(x: 0, y: 0, width: 640, height: 640))
    source.setFillColor(CGColor(gray: 1, alpha: 1))
    source.fill(CGRect(x: 0, y: 0, width: 320, height: 640))
    let image = source.makeImage()!
    let panel = CapturePanel(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
    let view = SelectionView(frame: frame, image: image)
    panel.contentView = view
    let box = CGRect(x: 96, y: 128, width: 128, height: 80)
    func highlight(_ name: String) -> CALayer {
        view.layer!.sublayers!.first { $0.name == name }!
    }
    let horizontal = highlight("selection-horizontal-highlight")
    let vertical = highlight("selection-vertical-highlight")

    func mouse(_ type: NSEvent.EventType, _ point: CGPoint) -> NSEvent {
        NSEvent.mouseEvent(with: type, location: point, modifierFlags: [], timestamp: 0,
                           windowNumber: panel.windowNumber, context: nil, eventNumber: 0,
                           clickCount: 1, pressure: 0)!
    }
    func move(_ point: CGPoint) { view.mouseMoved(with: mouse(.mouseMoved, point)) }
    func drag(_ from: CGPoint, to: CGPoint, during: (() -> Void)? = nil) {
        view.mouseDown(with: mouse(.leftMouseDown, from))
        view.mouseDragged(with: mouse(.leftMouseDragged, to))
        during?()
        view.mouseUp(with: mouse(.leftMouseUp, to))
    }

    // Start beyond the visible outline to exercise the larger grab area.
    let resizeCases: [(name: String, start: CGPoint, expected: CGRect)] = [
        ("left", CGPoint(x: 90, y: 168), CGRect(x: 108, y: 128, width: 116, height: 80)),
        ("right", CGPoint(x: 230, y: 168), CGRect(x: 96, y: 128, width: 140, height: 80)),
        ("bottom", CGPoint(x: 160, y: 122), CGRect(x: 96, y: 138, width: 128, height: 70)),
        ("top", CGPoint(x: 160, y: 214), CGRect(x: 96, y: 128, width: 128, height: 90)),
        ("bottom-left", CGPoint(x: 90, y: 122), CGRect(x: 108, y: 138, width: 116, height: 70)),
        ("bottom-right", CGPoint(x: 230, y: 122), CGRect(x: 96, y: 138, width: 140, height: 70)),
        ("top-left", CGPoint(x: 90, y: 214), CGRect(x: 108, y: 128, width: 116, height: 90)),
        ("top-right", CGPoint(x: 230, y: 214), CGRect(x: 96, y: 128, width: 140, height: 90))
    ]
    var cursors: [NSCursor] = []
    for (name, start, expected) in resizeCases {
        view.setSelection(box)
        move(start)
        let cursor = NSCursor.current
        precondition(cursor !== NSCursor.crosshair && cursor !== NSCursor.openHand, "Missing resize cursor at \(name)")
        cursors.append(cursor)
        drag(start, to: CGPoint(x: start.x + 12, y: start.y + 10)) {
            precondition(NSCursor.current === cursor, "Cursor changed during \(name) drag")
        }
        precondition(view.selection == expected, "Wrong resize at \(name)")
    }
    precondition(cursors[0] !== cursors[2] && cursors[4] !== cursors[5], "Resize directions need distinct cursors")

    let narrow = CGRect(x: 120, y: 120, width: 4, height: 4)
    for rect in [box, narrow] {
        view.setSelection(rect)
        let middle = CGPoint(x: rect.midX, y: rect.midY)
        move(middle)
        precondition(NSCursor.current === NSCursor.openHand)
        drag(middle, to: CGPoint(x: middle.x + 12, y: middle.y + 10)) {
            precondition(NSCursor.current === NSCursor.closedHand)
        }
        precondition(view.selection == rect.offsetBy(dx: 12, dy: 10))
    }

    view.setSelection(CGRect(x: 0, y: 0, width: 32, height: 40))
    drag(CGPoint(x: 1, y: 1), to: CGPoint(x: -20, y: -20))
    precondition(view.selection == CGRect(x: 0, y: 0, width: 32, height: 40), "Resize must stay within the screen")
    drag(CGPoint(x: 30, y: 20), to: CGPoint(x: -20, y: 20))
    precondition(view.selection == CGRect(x: 0, y: 0, width: 1, height: 40), "Resizing must keep a nonempty selection")

    view.setSelection(box)
    move(CGPoint(x: 300, y: 300))
    precondition(NSCursor.current === NSCursor.crosshair)
    precondition(horizontal.isHidden && vertical.isHidden, "Leaving the selection should clear the highlight")
    let bar = view.subviews.compactMap { $0 as? NSStackView }.first!
    move(CGPoint(x: bar.frame.midX, y: bar.frame.midY))
    precondition(NSCursor.current === NSCursor.arrow)
    precondition(horizontal.isHidden && vertical.isHidden, "The toolbar should clear the highlight")
    let toolbarMargin = CGPoint(x: bar.frame.minX + 1, y: bar.frame.midY)
    drag(toolbarMargin, to: CGPoint(x: 300, y: 300))
    precondition(view.selection == box, "Clicking toolbar padding must leave the selection intact")
    move(CGPoint(x: box.midX, y: box.maxY))
    precondition(!horizontal.isHidden && vertical.isHidden && abs(horizontal.frame.midY - box.maxY) <= 4,
                 "Hovering the top edge should highlight it")
    move(CGPoint(x: box.minX, y: box.midY))
    precondition(horizontal.isHidden && !vertical.isHidden && abs(vertical.frame.midX - box.minX) <= 4,
                 "Hovering the left edge should highlight it")
    let export = view.selectionImage()!
    let expected = image.cropping(to: CGRect(x: box.minX * 2, y: (frame.maxY - box.maxY) * 2,
                                             width: box.width * 2, height: box.height * 2))!
    func pixels(_ image: CGImage) -> Data {
        let ctx = bitmap(max(image.width, image.height))
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        return bytes(ctx)
    }
    precondition(pixels(export) == pixels(expected), "Hover feedback must stay out of the screenshot")
}

private func checkAnnotationColors() {
    guard ["rectangleMark", "arrowMark", "pixelColor"].allSatisfy({ id in trials.contains { $0.id == id } }) else { return }
    let frame = CGRect(x: 0, y: 0, width: 400, height: 400)
    let source = bitmap(800)
    source.setFillColor(NSColor.white.cgColor)
    source.fill(CGRect(x: 0, y: 0, width: 800, height: 800))
    source.setFillColor(InkColor(red: 0, green: 255, blue: 0).color.cgColor)
    source.fill(CGRect(x: 700, y: 0, width: 10, height: 1))
    let panel = CapturePanel(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
    let view = SelectionView(frame: frame, image: source.makeImage()!)
    panel.contentView = view
    let selection = CGRect(x: 16, y: 120, width: 280, height: 120)
    view.setSelection(selection)
    view.finished = { _, _, _ in preconditionFailure("Picking a color ended the capture") }
    let bar = view.subviews.compactMap { $0 as? NSStackView }.first!
    func button(_ title: String) -> NSButton? {
        bar.arrangedSubviews.compactMap { $0 as? NSStackView }.flatMap { $0.arrangedSubviews }
            .compactMap { $0 as? NSButton }.first { $0.accessibilityLabel() == title }
    }
    func mouse(_ type: NSEvent.EventType, _ point: CGPoint) -> NSEvent {
        NSEvent.mouseEvent(with: type, location: point, modifierFlags: [], timestamp: 0,
                           windowNumber: panel.windowNumber, context: nil, eventNumber: 0,
                           clickCount: 1, pressure: 1)!
    }
    func press(_ characters: String, keyCode: UInt16) {
        let key = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                   windowNumber: panel.windowNumber, context: nil, characters: characters,
                                   charactersIgnoringModifiers: characters, isARepeat: false, keyCode: keyCode)!
        view.keyDown(with: key)
    }
    func drag(_ start: CGPoint, _ end: CGPoint) {
        view.mouseDown(with: mouse(.leftMouseDown, start))
        view.mouseDragged(with: mouse(.leftMouseDragged, end))
        view.mouseUp(with: mouse(.leftMouseUp, end))
    }
    func clickPaletteOption(_ title: String) {
        button("标注颜色")!.performClick(nil)
        let option = button(title)!
        view.layoutSubtreeIfNeeded()
        let center = CGPoint(x: option.bounds.midX, y: option.bounds.midY)
        precondition(view.hitTest(view.convert(center, from: option)) === option)
        option.performClick(nil)
    }
    let rectangle = button("矩形")!
    rectangle.performClick(nil)
    precondition(button("取色") == nil && button("蓝色") == nil, "Colors should only be revealed by the color button")
    clickPaletteOption("蓝色")
    drag(CGPoint(x: 40, y: 150), CGPoint(x: 85, y: 195))
    let preview = view.subviews.compactMap { $0 as? StrokePreview }.first!

    func beginPicking() {
        precondition(button("取色") == nil)
        clickPaletteOption("取色")
        precondition(bar.isHidden && preview.isHidden, "Picking must hide the toolbar and annotations")
    }
    func checkResumed(color: String) {
        precondition(view.selection == selection && rectangle.accessibilityValue() as? Int == 1)
        precondition(!bar.isHidden && !preview.isHidden && preview.strokes.count == 1)
        precondition(button("标注颜色")!.accessibilityHelp()!.contains(color))
    }

    beginPicking()
    let naturalScreen = bitmap(800)
    naturalScreen.scaleBy(x: 2, y: 2)
    view.layer!.render(in: naturalScreen)
    precondition(bytes(naturalScreen) == bytes(source), "Picking must show the original screen without the selection overlay")
    press("\r", keyCode: 36)
    precondition(bar.isHidden, "Return must not finish the screenshot while picking")
    press("\u{1b}", keyCode: 53)
    checkResumed(color: "#007AFF")

    beginPicking()
    panel.sendEvent(mouse(.rightMouseDown, CGPoint(x: selection.midX, y: selection.midY)))
    checkResumed(color: "#007AFF")

    beginPicking()
    let pixel = CGPoint(x: 352, y: 0.25)
    drag(pixel, pixel)
    checkResumed(color: "#00FF00")
    drag(CGPoint(x: 105, y: 150), CGPoint(x: 145, y: 195))
    button("箭头")!.performClick(nil)
    drag(CGPoint(x: 172, y: 160), CGPoint(x: 235, y: 160))

    var expected: [(point: CGPoint, hex: String)] = [
        (CGPoint(x: 40, y: 170), "#007AFF"),
        (CGPoint(x: 105, y: 170), "#00FF00"),
        (CGPoint(x: 200, y: 160), "#00FF00")
    ]
    if let brush = button("画笔") {
        brush.performClick(nil)
        drag(CGPoint(x: 40, y: 218), CGPoint(x: 90, y: 218))
        expected.append((CGPoint(x: 65, y: 218), "#00FF00"))
    }
    clickPaletteOption("紫色")
    if let solid = button("实色遮挡") {
        solid.performClick(nil)
        drag(CGPoint(x: 110, y: 207), CGPoint(x: 152, y: 231))
        expected.append((CGPoint(x: 130, y: 218), "#AF52DE"))
    }
    if let numbering = button("连续编号") {
        numbering.performClick(nil)
        let marker = CGPoint(x: 208, y: 216)
        drag(marker, marker)
        expected.append((CGPoint(x: marker.x + 8, y: marker.y), "#AF52DE"))
    }

    precondition(preview.strokes.count == expected.count)
    let result = view.selectionImage()!
    func exportedHex(at point: CGPoint) -> String {
        let rect = CGRect(x: (point.x - selection.minX) * 2, y: (selection.maxY - point.y) * 2, width: 1, height: 1)
        let sample = bitmap(1)
        sample.draw(result.cropping(to: rect)!, in: CGRect(x: 0, y: 0, width: 1, height: 1))
        let rgba = bytes(sample)
        return InkColor(red: rgba[0], green: rgba[1], blue: rgba[2]).hex
    }
    for (point, hex) in expected {
        precondition(exportedHex(at: point) == hex, "An annotation should retain the color it was drawn with")
    }
}

private func checkTextAnnotations() {
    guard let tool = trials.first(where: { $0.id == "textMark" }) else { return }
    let frame = CGRect(x: 0, y: 0, width: 400, height: 400)
    let source = bitmap(800)
    source.setFillColor(NSColor.white.cgColor)
    source.fill(CGRect(x: 0, y: 0, width: source.width, height: source.height))
    let panel = CapturePanel(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
    let view = SelectionView(frame: frame, image: source.makeImage()!)
    panel.contentView = view
    let selection = CGRect(x: 20, y: 120, width: 330, height: 170)
    view.setSelection(selection)
    let bar = view.subviews.compactMap { $0 as? NSStackView }.first!
    func button(_ title: String) -> NSButton {
        bar.arrangedSubviews.compactMap { $0 as? NSStackView }.flatMap { $0.arrangedSubviews }
            .compactMap { $0 as? NSButton }.first { $0.accessibilityLabel() == title }!
    }
    var field: NSTextField? {
        view.subviews.compactMap { $0 as? NSTextField }.first { $0.isEditable }
    }
    var strokes: [Stroke] {
        view.subviews.compactMap { $0 as? StrokePreview }.first?.strokes ?? []
    }
    func startDraft(at point: CGPoint = CGPoint(x: 42, y: 250)) -> NSTextField {
        for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
            let event = NSEvent.mouseEvent(with: type, location: point, modifierFlags: [], timestamp: 0,
                                           windowNumber: panel.windowNumber, context: nil, eventNumber: 0,
                                           clickCount: 1, pressure: 1)!
            if type == .leftMouseDown { view.mouseDown(with: event) } else { view.mouseUp(with: event) }
        }
        guard let field else { preconditionFailure("The text tool should open an editable field") }
        return field
    }
    func enter(_ text: String, in field: NSTextField) -> NSTextView {
        if let editor = field.currentEditor() as? NSTextView {
            editor.string = text
            return editor
        }
        field.stringValue = text
        return NSTextView()
    }
    func hasBlueText(_ image: CGImage) -> Bool {
        let ctx = bitmap(max(image.width, image.height))
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        let rgba = bytes(ctx)
        return stride(from: 0, to: rgba.count, by: 4).contains { index in
            rgba[index] < 120 && rgba[index + 1] < 205 && rgba[index + 2] > 230
        }
    }
    func command(_ key: String, code: UInt16, shift: Bool = false, asKeyEquivalent: Bool = false) {
        let event = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: shift ? [.shift, .command] : .command,
                                     timestamp: 0, windowNumber: panel.windowNumber, context: nil, characters: key,
                                     charactersIgnoringModifiers: key, isARepeat: false, keyCode: code)!
        if asKeyEquivalent {
            precondition(panel.performKeyEquivalent(with: event))
        } else {
            panel.sendEvent(event)
        }
    }

    let textButton = button("文字")
    textButton.performClick(nil)
    precondition(textButton.accessibilityValue() as? Int == 1)
    view.setInk(InkColor(red: 0, green: 122, blue: 255))
    let draft = startDraft()
    let editor = enter("中文 ABC", in: draft)
    precondition(view.control(draft, textView: editor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
    precondition(field == nil && strokes.count == 1 && strokes[0].toolID == tool.id)
    let firstExport = view.selectionImage()!
    precondition(firstExport.width == 660 && firstExport.height == 340 && hasBlueText(firstExport))

    let canceled = startDraft(at: CGPoint(x: selection.maxX - 6, y: selection.maxY - 4))
    precondition(selection.contains(canceled.frame), "The editor must fit near the selection edge")
    let canceledEditor = enter("临时文字", in: canceled)
    precondition(view.control(canceled, textView: canceledEditor, doCommandBy: #selector(NSResponder.cancelOperation(_:))))
    precondition(field == nil && strokes.count == 1)
    let empty = startDraft()
    let emptyEditor = enter("  ", in: empty)
    precondition(view.control(empty, textView: emptyEditor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
    precondition(field == nil && strokes.count == 1)

    let composing = startDraft()
    guard let composingEditor = composing.currentEditor() as? NSTextView else {
        preconditionFailure("The text tool must start native editing on the first click")
    }
    composingEditor.setMarkedText("zhong", selectedRange: NSRange(location: 5, length: 0),
                                 replacementRange: NSRange(location: NSNotFound, length: 0))
    precondition(composingEditor.hasMarkedText())
    precondition(view.control(composing, textView: composingEditor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
    precondition(field === composing && strokes.count == 1, "Return must wait for the input method to finish")
    precondition(view.control(composing, textView: composingEditor, doCommandBy: #selector(NSResponder.cancelOperation(_:))))
    precondition(field == nil && strokes.count == 1, "Escape must cancel the draft without ending the capture")

    button("撤销").performClick(nil)
    precondition(strokes.isEmpty && !hasBlueText(view.selectionImage()!))

    let edge = CGPoint(x: selection.maxX - 2, y: selection.midY)
    let edgeField = startDraft(at: edge)
    let edgeEditor = edgeField.currentEditor() as! NSTextView
    edgeEditor.insertText("X", replacementRange: NSRange(location: NSNotFound, length: 0))
    command("z", code: 6)
    precondition(edgeEditor.string.isEmpty)
    command("Z", code: 6, shift: true)
    precondition(edgeEditor.string == "X")
    command("a", code: 0, asKeyEquivalent: true)
    precondition(edgeEditor.selectedRange() == NSRange(location: 0, length: 1) && view.selection == selection)
    precondition(view.control(edgeField, textView: edgeEditor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
    precondition(strokes.count == 1 && abs(strokes[0].points[0].x - edge.x) < 18)
    precondition(hasBlueText(view.selectionImage()!))
    button("撤销").performClick(nil)

    let wide = startDraft()
    let wideEditor = wide.currentEditor() as! NSTextView
    let longText = String(repeating: "原文", count: 24)
    wideEditor.insertText(longText, replacementRange: NSRange(location: NSNotFound, length: 0))
    precondition(wide.accessibilityHelp()?.contains("超出") == true)
    precondition(view.control(wide, textView: wideEditor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
    view.finished = { _, _, _ in preconditionFailure("An overflowing draft must not be silently exported") }
    button("复制").performClick(nil)
    precondition(field === wide && wideEditor.string == longText && strokes.isEmpty)
    command("a", code: 0)
    wideEditor.insertText("  短句", replacementRange: NSRange(location: NSNotFound, length: 0))
    precondition(wide.accessibilityHelp() == nil)
    precondition(wideEditor.string == "  短句")
    precondition(view.control(wide, textView: wideEditor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
    precondition(field == nil && strokes.count == 1 && hasBlueText(view.selectionImage()!))
    let indented = pngData(view.selectionImage()!)!
    button("撤销").performClick(nil)
    let plain = startDraft()
    let plainEditor = enter("短句", in: plain)
    precondition(view.control(plain, textView: plainEditor, doCommandBy: #selector(NSResponder.insertNewline(_:))))
    precondition(pngData(view.selectionImage()!)! != indented, "Intentional indentation must be retained on export")
    button("撤销").performClick(nil)

    view.setSelection(frame)
    let nearToolbar = startDraft(at: CGPoint(x: bar.frame.midX, y: bar.frame.minY - 3))
    precondition(!nearToolbar.frame.intersects(bar.frame), "The text editor must stay clear of an overlapping toolbar")
    let toolbarEditor = enter("", in: nearToolbar)
    precondition(view.control(nearToolbar, textView: toolbarEditor, doCommandBy: #selector(NSResponder.cancelOperation(_:))))
    view.setSelection(selection)

    let copiedDraft = startDraft()
    _ = enter("未确认的文字 draft", in: copiedDraft)
    var copied = false
    view.finished = { output, pin, _ in
        copied = !pin && output.map(hasBlueText) == true
    }
    button("复制").performClick(nil)
    precondition(copied && field == nil, "Copy must include the active draft")
}

private func checkNumberInk() {
    guard let tool = trials.first(where: { $0.id == "numberMark" })?.stroke else { return }
    let samples: [(ink: InkColor, digit: UInt8)] = [
        (InkColor(red: 255, green: 59, blue: 48), 255),
        (InkColor(red: 175, green: 82, blue: 222), 255),
        (InkColor(red: 255, green: 214, blue: 10), 0),
        (InkColor(red: 255, green: 255, blue: 255), 0)
    ]
    let clip = CGRect(x: 0, y: 0, width: 32, height: 32)
    let strokes = samples.map { sample in
        Stroke(toolID: "numberMark", tool: tool, clip: clip, number: 8,
               origin: CGPoint(x: 16, y: 16), ink: sample.ink.color.cgColor)
    }
    for (stroke, sample) in zip(strokes, samples) {
        let ctx = bitmap(64)
        ctx.scaleBy(x: 2, y: 2)
        stroke.draw(in: ctx)
        let rgba = bytes(ctx)
        let background = [sample.ink.red, sample.ink.green, sample.ink.blue]
        var foundDigit = false, foundBackground = false
        // The central square includes the glyph and excludes the circle's outside edge.
        for y in 20..<44 {
            for x in 20..<44 {
                let offset = y * ctx.bytesPerRow + x * 4
                let channels = rgba[offset..<(offset + 3)]
                foundDigit = foundDigit || channels.allSatisfy { $0 == sample.digit }
                foundBackground = foundBackground || channels.elementsEqual(background)
                for (channel, base) in zip(channels, background) {
                    precondition((min(base, sample.digit)...max(base, sample.digit)).contains(channel),
                                 "Number edges should only blend the solid digit with its badge color")
                }
            }
        }
        precondition(foundDigit && foundBackground, "The badge and digit should keep their solid colors")
    }
}

func runRegressionChecks() throws {
    _ = NSApplication.shared
    checkReleaseUpdates()
    checkPreview()
    checkSelectionAdjustment()
    checkAnnotationColors()
    checkNumberInk()
    checkTextAnnotations()
    let viewSize = 320
    let source = bitmap(viewSize * 2)
    source.setFillColor(red: 0.5, green: 0.75, blue: 1, alpha: 1)
    source.fill(CGRect(x: 0, y: 0, width: source.width, height: source.height))
    let frame = CGRect(x: 0, y: 0, width: viewSize, height: viewSize)
    let panel = CapturePanel(contentRect: frame, styleMask: .borderless, backing: .buffered, defer: false)
    let view = SelectionView(frame: frame, image: source.makeImage()!)
    panel.contentView = view
    view.setSelection(CGRect(x: 4, y: 10, width: 100, height: 90))
    checkToolbar(image: source.makeImage()!)
    let slice = view.selectionImage()!, pin = view.selectionImage(forPin: true)!
    precondition(slice.width == 200 && pin.height == 180)
    var trial = Trial("回归测试", "")
    trial.stroke = StrokeTool { ctx, points, _ in ctx.fill(CGRect(origin: points[0], size: CGSize(width: 6, height: 6))) }
    view.selectTool(trial)
    func mouse(_ type: NSEvent.EventType, _ n: Int) -> NSEvent {
        NSEvent.mouseEvent(with: type, location: CGPoint(x: n, y: n), modifierFlags: [], timestamp: 0,
                           windowNumber: panel.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)!
    }
    view.mouseDown(with: mouse(.leftMouseDown, 20))
    view.mouseUp(with: mouse(.leftMouseUp, 30))
    view.mouseDown(with: mouse(.leftMouseDown, 40))
    let undo = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0,
                                windowNumber: panel.windowNumber, context: nil, characters: "z", charactersIgnoringModifiers: "z",
                                isARepeat: false, keyCode: 6)!
    view.keyDown(with: undo)
    view.mouseUp(with: mouse(.leftMouseUp, 50))
    let strokes = view.subviews.compactMap { $0 as? StrokePreview }.first!.strokes
    precondition(strokes.count == 1 && strokes[0].points.last == CGPoint(x: 30, y: 30))

    let temp = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".png")
    defer { try? FileManager.default.removeItem(at: temp) }
    try savePNG(slice, to: temp)
    let annotated = view.selectionImage()!
    try savePNG(annotated, to: temp)
    let disk = CGImageSourceCreateWithURL(temp as CFURL, nil)!
    let copy = CGImageSourceCreateWithData(pngData(annotated)! as CFData, nil)!
    func rendered(_ source: CGImageSource) -> Data {
        let image = CGImageSourceCreateImageAtIndex(source, 0, nil)!
        precondition(image.width == 200 && image.height == 180)
        let ctx = bitmap(256)
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: image.width, height: image.height))
        return bytes(ctx)
    }
    precondition(rendered(disk) == rendered(copy))
    let workerReleased = DispatchSemaphore(value: 0)
    var cancelled = false
    view.recognize("取消识别测试", emptyMessage: "", cancel: { cancelled = true }) { _ in
        guard workerReleased.wait(timeout: .now() + 5) == .success else { fatalError("Worker timed out") }
        throw CocoaError(.userCancelled)
    }
    guard let progress = panel.attachedSheet else { fatalError("Missing recognition sheet") }
    panel.endSheet(progress, returnCode: .alertFirstButtonReturn)
    progress.orderOut(nil)
    view.recognize("测试重复请求", emptyMessage: "", cancel: {}) { _ in fatalError("Duplicate recognition") }
    workerReleased.signal()
    let deadline = Date(timeIntervalSinceNow: 5)
    while (view.recognitionRunning || !cancelled) && Date() < deadline {
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.02))
    }
    precondition(cancelled && !view.recognitionRunning && panel.attachedSheet == nil)
    print("通过选区调整、文字标注、局部重绘、拖动撤销、Retina 裁剪、PNG 替换保存和识别取消检查")
}
