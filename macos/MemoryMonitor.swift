import AppKit

private struct MemoryPoint {
    let time: TimeInterval
    let mib: Double?
}

private final class MemoryPlot: NSView {
    static let duration: TimeInterval = 120
    private(set) var points: [MemoryPoint] = []

    func append(_ point: MemoryPoint) {
        let cutoff = point.time - Self.duration
        let expired = points.prefix { $0.time < cutoff }.count
        if expired > 0 { points.removeFirst(expired) }
        points.append(point)
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        guard let now = points.last?.time else { return }
        let plot = CGRect(x: 0, y: 22, width: bounds.width - 56, height: bounds.height - 34)
        let maxValue = points.reduce(0.0) { max($0, $1.mib ?? 0) }
        let ceiling = max(20, ceil(maxValue / 20) * 20)
        let labels: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular),
            .foregroundColor: NSColor.secondaryLabelColor
        ]
        for fraction in [0.0, 0.5, 1.0] {
            let y = plot.minY + plot.height * fraction
            NSColor.separatorColor.setStroke()
            NSBezierPath.strokeLine(from: CGPoint(x: plot.minX, y: y), to: CGPoint(x: plot.maxX, y: y))
            String(format: "%.0f MiB", ceiling * fraction).draw(at: CGPoint(x: plot.maxX + 5, y: y - 6), withAttributes: labels)
        }
        "2 分钟前".draw(at: .zero, withAttributes: labels)
        "现在".draw(at: CGPoint(x: plot.maxX - 24, y: 0), withAttributes: labels)

        let path = NSBezierPath()
        var previous: TimeInterval?
        var lastPoint: CGPoint?
        for sample in points {
            guard let value = sample.mib else { previous = nil; continue }
            let x = plot.maxX - (now - sample.time) / Self.duration * plot.width
            let pt = CGPoint(x: x, y: plot.minY + value / ceiling * plot.height)
            if let previous, sample.time - previous < 1 { path.line(to: pt) } else { path.move(to: pt) }
            previous = sample.time
            lastPoint = pt
        }
        NSColor.systemBlue.set()
        path.lineWidth = 1.8
        path.stroke()
        if let p = lastPoint {
            NSBezierPath(ovalIn: CGRect(x: p.x - 2, y: p.y - 2, width: 4, height: 4)).fill()
        }
    }
}

final class MemoryMonitor: NSObject, NSWindowDelegate {
    private let parentPID: pid_t
    private let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 540, height: 300),
                                  styleMask: [.titled, .closable], backing: .buffered, defer: false)
    private let plot = MemoryPlot()
    private let current = NSTextField(labelWithString: "")
    private let detail = NSTextField(labelWithString: "")
    private var timer: Timer?
    private var peak = 0.0
    private var children = [pid_t](repeating: 0, count: 16)

    init(parentPID: pid_t) {
        self.parentPID = parentPID
        super.init()
        window.title = "内存占用记录"
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.center()
        guard let content = window.contentView else { return }
        let title = NSTextField(labelWithString: "菜单栏与截图进程")
        title.font = .systemFont(ofSize: 13, weight: .medium)
        current.font = .monospacedDigitSystemFont(ofSize: 27, weight: .medium)
        detail.font = .systemFont(ofSize: 12)
        detail.textColor = .secondaryLabelColor
        title.frame = CGRect(x: 20, y: 261, width: 500, height: 20)
        current.frame = CGRect(x: 20, y: 223, width: 500, height: 37)
        plot.frame = CGRect(x: 20, y: 55, width: 500, height: 157)
        detail.frame = CGRect(x: 20, y: 17, width: 505, height: 22)
        for view in [title, current, plot, detail] { content.addSubview(view) }
    }

    func show() {
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
        sample()
        let timer = Timer(timeInterval: 0.25, repeats: true) { [weak self] _ in self?.sample() }
        timer.tolerance = 0.025
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    private func workloadBytes() -> Int64? {
        var total = process_footprint(parentPID)
        guard total >= 0 else { return nil }
        while true {
            let capacity = Int32(children.count * MemoryLayout<pid_t>.stride)
            let bytes = proc_listpids(UInt32(PROC_PPID_ONLY), UInt32(parentPID), &children, capacity)
            guard bytes > 0 else { return nil }
            if bytes >= capacity {
                children += [pid_t](repeating: 0, count: children.count)
                continue
            }
            for pid in children.prefix(Int(bytes) / MemoryLayout<pid_t>.stride) where pid > 0 && pid != getpid() {
                total += max(0, process_footprint(pid)) // A capture may have just exited.
            }
            return total
        }
    }

    private func sample() {
        let value = workloadBytes().map { Double($0) / 1_048_576 }
        plot.append(MemoryPoint(time: ProcessInfo.processInfo.systemUptime, mib: value))
        if let value {
            peak = max(peak, value)
            current.stringValue = String(format: "%.1f MiB", value)
        } else { current.stringValue = "暂无读数" }
        let observer = process_footprint(getpid())
        let observerText = observer >= 0 ? String(format: "%.1f MiB", Double(observer) / 1_048_576) : "—"
        detail.stringValue = String(format: "本次采样峰值 %.1f MiB     ·     每 0.25 秒采样     ·     记录窗口另占 %@", peak, observerText)
    }

    func windowWillClose(_ notification: Notification) {
        timer?.invalidate()
        NSApp.terminate(nil)
    }
}
