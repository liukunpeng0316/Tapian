import AppKit
import Vision

func textRecognition() -> Trial {
    var trial = Trial("识别并复制文字", "框选中英文文字后从工具栏启动，本机识别并复制。")
    trial.toolbarIcon = "text.viewfinder"
    trial.toolbarOrder = 20
    trial.selectionAction = { view in
        let request = VNRecognizeTextRequest()
        view.recognize("正在识别文字…", emptyMessage: "选区中未识别到文字。", cancel: { request.cancel() }) { image in
            try recognizeScreenshotText(image, request: request)
        }
    }
    return trial
}

func recognizeScreenshotText(_ image: CGImage, request: VNRecognizeTextRequest = VNRecognizeTextRequest()) throws -> String {
    request.recognitionLevel = .accurate
    request.recognitionLanguages = ["zh-Hans", "en-US"]
    try VNImageRequestHandler(cgImage: image).perform([request])
    return (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n")
}
