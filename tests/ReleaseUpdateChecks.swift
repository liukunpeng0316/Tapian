import Foundation

func checkReleaseUpdates() {
    func response(_ tag: String, draft: Bool = false, prerelease: Bool = false) -> ReleaseUpdate {
        let data = try! JSONSerialization.data(withJSONObject: [
            "tag_name": tag, "body": " 更新说明\n", "draft": draft, "prerelease": prerelease,
            "html_url": "https://example.org/unused"
        ])
        return ReleaseUpdate.read(installed: "0.1.2", data: data, status: 200, error: nil)
    }
    precondition(response("v0.1.2") == .current)
    precondition(response("v0.1.1") == .current)
    precondition(response("v0.1.10") == .available(tag: "v0.1.10", notes: "更新说明"))
    for response in [response("v0.1.3", draft: true), response("v0.1.3", prerelease: true),
                     response("v0.1.3-rc.1"), response("v0.01.3"), response("v0.1.3/../../foo")] {
        guard case .failed = response else { preconditionFailure("Expected an invalid release") }
    }
    let unpublished = ReleaseUpdate.read(installed: "0.1.2", data: nil, status: 404, error: nil)
    precondition(unpublished == .unpublished)
    for response in [ReleaseUpdate.read(installed: "0.1.2", data: nil, status: 403, error: nil),
                     ReleaseUpdate.read(installed: "0.1.2", data: nil, status: 200, error: nil),
                     ReleaseUpdate.read(installed: "0.1.2", data: nil, status: nil, error: URLError(.timedOut))] {
        guard case .failed = response else { preconditionFailure("Expected a failed request") }
    }
}
