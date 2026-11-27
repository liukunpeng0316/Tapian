import AppKit
import Vision

func qrRecognition() -> Trial {
    var trial = Trial("读取二维码", "框选二维码后从工具栏读取并复制内容。")
    trial.toolbarIcon = "qrcode.viewfinder"
    trial.toolbarOrder = 21
    trial.selectionAction = { view in
        let request = VNDetectBarcodesRequest()
        view.recognize("正在读取二维码…", emptyMessage: "选区中未找到可读取的二维码。", cancel: { request.cancel() }) { image in
            try readScreenshotQR(image, request: request)
        }
    }
    return trial
}

func readScreenshotQR(_ image: CGImage, request: VNDetectBarcodesRequest = VNDetectBarcodesRequest()) throws -> String {
    request.symbologies = [.qr]
    try VNImageRequestHandler(cgImage: image).perform([request])
    return (request.results ?? []).compactMap(\.payloadStringValue).joined(separator: "\n")
}
