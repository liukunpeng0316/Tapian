import AppKit

private struct GitHubRelease: Decodable {
    let tag_name: String
    let body: String?
    let draft: Bool
    let prerelease: Bool
}

enum ReleaseUpdate: Equatable {
    case current
    case available(tag: String, notes: String)
    case unpublished
    case failed(String)

    private static func versionNumbers(_ version: Substring) -> [UInt]? {
        let parts = version.split(separator: ".", omittingEmptySubsequences: false)
        guard parts.count == 3 else { return nil }
        var numbers: [UInt] = []
        for part in parts {
            guard !part.isEmpty, part.utf8.allSatisfy({ (48...57).contains($0) }),
                  part.count == 1 || part.first != "0", let number = UInt(part) else { return nil }
            numbers.append(number)
        }
        return numbers
    }

    static func read(installed: String, data: Data?, status: Int?, error: Error?) -> Self {
        if let error { return .failed(error.localizedDescription) }
        if status == 404 { return .unpublished }
        guard status == 200 else {
            return .failed(status.map { "GitHub 返回 HTTP \($0)，请稍后再试。" } ?? "未收到有效的网络响应。")
        }
        guard let data, let release = try? JSONDecoder().decode(GitHubRelease.self, from: data),
              !release.draft, !release.prerelease, release.tag_name.hasPrefix("v"),
              let newest = versionNumbers(release.tag_name.dropFirst()),
              let local = versionNumbers(installed[...]) else { return .failed("无法读取有效的正式版本号。") }
        guard local.lexicographicallyPrecedes(newest) else { return .current }
        let notes = (release.body ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        return .available(tag: release.tag_name, notes: String(notes.prefix(600)))
    }
}

final class UpdateCheck {
    private static let repository = "liukunpeng0316/Tapian"
    private var checking = false

    func check(_ item: NSMenuItem? = nil) {
        guard !checking else { return }
        checking = true
        let title = item?.title
        item?.title = "正在检查更新…"
        let installed = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
        let url = URL(string: "https://api.github.com/repos/\(Self.repository)/releases/latest")!
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 12)
        request.setValue("Tapian", forHTTPHeaderField: "User-Agent")
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        let session = URLSession(configuration: .ephemeral)
        session.dataTask(with: request) { data, response, error in
            let result = ReleaseUpdate.read(installed: installed, data: data,
                                            status: (response as? HTTPURLResponse)?.statusCode, error: error)
            DispatchQueue.main.async {
                if let title { item?.title = title }
                defer { self.checking = false }
                self.show(result, installed: installed)
            }
        }.resume()
        session.finishTasksAndInvalidate()
    }

    private func show(_ result: ReleaseUpdate, installed: String) {
        let alert = NSAlert()
        switch result {
        case .current:
            alert.messageText = "当前无需更新"
            alert.informativeText = "已安装拓片 \(installed)。"
        case let .available(tag, notes):
            alert.messageText = "发现拓片 \(tag.dropFirst())"
            alert.informativeText = "当前版本为 \(installed)。" + (notes.isEmpty ? "" : "\n\n" + notes)
            alert.addButton(withTitle: "前往下载")
            alert.addButton(withTitle: "稍后")
        case .unpublished:
            alert.messageText = "暂时没有可查询的公开版本"
            alert.informativeText = "已安装拓片 \(installed)。请在正式版发布后再试。"
        case let .failed(reason):
            alert.messageText = "检查更新失败"
            alert.informativeText = reason
        }
        NSApp.activate(ignoringOtherApps: true)
        if alert.runModal() == .alertFirstButtonReturn, case let .available(tag, _) = result {
            let url = URL(string: "https://github.com/\(Self.repository)/releases/tag/\(tag)")!
            if !NSWorkspace.shared.open(url) {
                let failure = NSAlert()
                failure.messageText = "无法打开浏览器"
                failure.informativeText = url.absoluteString
                failure.runModal()
            }
        }
    }
}
