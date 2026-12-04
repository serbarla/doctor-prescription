#!/usr/bin/swift
// /// block
// name = "pdfkit-verify"
// summary = "Verify synthetic PDF text, page sizes and rasterized QR codes with macOS PDFKit and Vision."
// effects = "reads; optionally writes page PNGs to the supplied directory"
// example = ["--path", "synthetic.pdf", "--expected-qr", "https://example.test/verify/opaque", "--text", "MEDICACIÓN"]
//
// [returns]
// keys = ["ok", "pages", "text_checks", "qr_match"]
// doc = "Page dimensions are PDF points; text checks contain only booleans. No PDF text or QR payload is printed."
//
// [params]
// path = { type = "str", required = true, help = "path to a synthetic PDF" }
// expected-qr = { type = "str", help = "exact expected QR payload; mutually exclusive with --no-qr" }
// no-qr = { type = "bool", default = false, help = "require no QR code to be detected" }
// images-dir = { type = "str", help = "existing directory for page PNGs" }
// text = { type = "str", help = "required extracted text; may be specified more than once" }
// ///
import Foundation
import PDFKit
import Vision
import CoreGraphics
import ImageIO

struct VerificationError: Error {
    let message: String
}

func fail(_ message: String) throws -> Never {
    throw VerificationError(message: message)
}

func verify() throws -> [String: Any] {
    var path: String?
    var expectedQR: String?
    var noQR = false
    var expectedText: [String] = []
    var imagesDirectory: String?
    let arguments = Array(CommandLine.arguments.dropFirst())
    var index = 0
    while index < arguments.count {
        let option = arguments[index]
        index += 1
        if option == "--no-qr" {
            noQR = true
            continue
        }
        guard ["--path", "--expected-qr", "--text", "--images-dir"].contains(option), index < arguments.count else {
            try fail("invalid arguments")
        }
        let value = arguments[index]
        index += 1
        guard !value.isEmpty else { try fail("empty argument") }
        switch option {
        case "--path":
            guard path == nil else { try fail("duplicate path") }
            path = value
        case "--expected-qr":
            guard expectedQR == nil else { try fail("duplicate expected QR") }
            expectedQR = value
        case "--images-dir":
            guard imagesDirectory == nil else { try fail("duplicate images directory") }
            imagesDirectory = value
        default:
            expectedText.append(value)
        }
    }
    guard let path, (expectedQR != nil) != noQR else {
        try fail("provide a path and either --expected-qr or --no-qr")
    }
    guard let document = PDFDocument(url: URL(fileURLWithPath: path)), !document.isLocked, document.pageCount > 0 else {
        try fail("unable to open PDF")
    }
    var pages: [[String: Any]] = []
    var foundText = Array(repeating: false, count: expectedText.count)
    var qrCount = 0
    var unexpectedQR = false
    for pageIndex in 0..<document.pageCount {
        guard let page = document.page(at: pageIndex) else { try fail("unable to read PDF page") }
        let bounds = page.bounds(for: .mediaBox)
        guard bounds.width > 0, bounds.height > 0, bounds.width.isFinite, bounds.height.isFinite else {
            try fail("invalid PDF page dimensions")
        }
        let text = page.string ?? ""
        let pageText = expectedText.enumerated().map { index, expected in
            let found = text.contains(expected)
            foundText[index] = foundText[index] || found
            return found
        }
        let scale: CGFloat = 2.5
        let width = Int(ceil(bounds.width * scale))
        let height = Int(ceil(bounds.height * scale))
        guard let context = CGContext(data: nil, width: width, height: height, bitsPerComponent: 8,
                                      bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
            try fail("unable to rasterize PDF page")
        }
        context.setFillColor(gray: 1, alpha: 1)
        context.fill(CGRect(x: 0, y: 0, width: width, height: height))
        context.scaleBy(x: scale, y: scale)
        context.translateBy(x: -bounds.minX, y: -bounds.minY)
        page.draw(with: .mediaBox, to: context)
        guard let image = context.makeImage() else { try fail("unable to rasterize PDF page") }
        if let imagesDirectory {
            let url = URL(fileURLWithPath: imagesDirectory, isDirectory: true)
                .appendingPathComponent("page-\(pageIndex + 1).png")
            guard let destination = CGImageDestinationCreateWithURL(url as CFURL, "public.png" as CFString, 1, nil) else {
                try fail("unable to write page image")
            }
            CGImageDestinationAddImage(destination, image, nil)
            guard CGImageDestinationFinalize(destination) else { try fail("unable to write page image") }
        }
        let request = VNDetectBarcodesRequest()
        request.symbologies = [.qr]
        do {
            try VNImageRequestHandler(cgImage: image, options: [:]).perform([request])
        } catch {
            try fail("QR detection failed")
        }
        let observations = request.results ?? []
        qrCount += observations.count
        for observation in observations {
            if expectedQR == nil || observation.payloadStringValue != expectedQR {
                unexpectedQR = true
            }
        }
        pages.append(["width_pt": Double(bounds.width), "height_pt": Double(bounds.height),
                      "text_checks": pageText, "qr_count": observations.count])
    }
    let qrMatch = noQR ? qrCount == 0 : qrCount > 0 && !unexpectedQR
    let ok = foundText.allSatisfy { $0 } && qrMatch
    var result: [String: Any] = ["ok": ok, "pages": pages, "text_checks": foundText, "qr_match": qrMatch]
    if !ok { result["error"] = "PDF verification failed" }
    return result
}

do {
    let result = try verify()
    let data = try JSONSerialization.data(withJSONObject: result, options: [.sortedKeys])
    print(String(decoding: data, as: UTF8.self))
    exit((result["ok"] as? Bool) == true ? 0 : 1)
} catch let error as VerificationError {
    let data = try! JSONSerialization.data(withJSONObject: ["error": error.message], options: [.sortedKeys])
    print(String(decoding: data, as: UTF8.self))
    exit(1)
} catch {
    print("{\"error\":\"verification failed\"}")
    exit(1)
}
