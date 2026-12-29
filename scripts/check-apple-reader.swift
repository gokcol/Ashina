// Independent PDFKit checks for the synthetic outputs of the Rust tests.
// See docs/reliability-3.8.1.md. Requires no user PDFs or signing identity.
import Foundation
import PDFKit

func checkReview(_ url: URL, reviewed: Bool) {
    guard let doc = PDFDocument(url: url), doc.pageCount == 2, let page = doc.page(at: 0) else {
        fatalError("PDFKit could not open both pages")
    }
    let marks = page.annotations
    precondition(marks.contains { $0.fieldName == "Code" && $0.widgetStringValue == "AB-123" })
    precondition(marks.contains { $0.userName == "Alex" && $0.contents == "Check quantity" })
    precondition(marks.contains { $0.userName == "Kai" && $0.contents == "Checked" })
    precondition(doc.outlineRoot?.child(at: 0)?.label == "Appendix")
    let text = "İstanbul, ığüşöç · Grüße aus Köln · 漢字 日本語 한글 · مرحبا بالعالم · שלום"
    for author in ["İpek Şahin", "李 明"] {
        precondition(marks.contains { $0.userName == author && $0.contents == text } == reviewed)
    }
    print("\(url.lastPathComponent) passed PDFKit checks for fields, comments and bookmarks")
}

// Read each incremental revision separately. The fourth file restores the first
// edit's values, so PDFKit should produce exactly the same pixels for both.
func checkMixed(_ folder: URL) {
    var images: [Data] = []
    for (revision, item, code) in [("source", "A", "AB-123"), ("first", "B", "TR-035"),
                                   ("second", "C", "DE-456"), ("last", "B", "TR-035")] {
        let url = folder.appendingPathComponent("mixed-\(revision).pdf")
        guard let doc = PDFDocument(url: url), doc.pageCount == 2, let page = doc.page(at: 0),
              let text = page.string,
              let ctx = CGContext(data: nil, width: 400, height: 500, bitsPerComponent: 8,
                                  bytesPerRow: 1600, space: CGColorSpaceCreateDeviceRGB(),
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { fatalError("Could not load \(url.lastPathComponent)") }
        precondition(text.contains("Item \(item)") && text.contains("İzmir · Grüße"), text)
        precondition(doc.page(at: 1)?.string?.contains("Item A") == true)
        precondition(page.annotations.contains { $0.fieldName == "Code" && $0.widgetStringValue == code })
        precondition(page.annotations.contains { $0.type == "Square" } == (revision != "source"))
        ctx.setFillColor(gray: 1, alpha: 1)
        ctx.fill(CGRect(x: 0, y: 0, width: 400, height: 500))
        page.draw(with: .mediaBox, to: ctx)
        ctx.flush()
        images.append(Data(bytes: ctx.data!, count: 1600 * 500))
    }
    precondition(images[0] != images[1] && images[1] != images[2] && images[1] == images[3])
    print("PDFKit verified all four revisions of the signed text, form and gradient fixture")
}

func measure(_ bytes: Data) {
    // Match tests/reader_comparison.rs. Include document parsing, discard pass 0.
    for pass in 0..<8 {
        autoreleasepool {
            let start = DispatchTime.now().uptimeNanoseconds
            guard let doc = PDFDocument(data: bytes), doc.pageCount == 120 else {
                fatalError("Expected the 120-page reader fixture")
            }
            var first: UInt64 = 0
            for index in 0..<120 {
                autoreleasepool {
                    guard let page = doc.page(at: index),
                          let ctx = CGContext(data: nil, width: 800, height: 1000,
                                              bitsPerComponent: 8, bytesPerRow: 3200,
                                              space: CGColorSpaceCreateDeviceRGB(),
                                              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
                    else { fatalError("Could not render page") }
                    ctx.setFillColor(gray: 1, alpha: 1)
                    ctx.fill(CGRect(x: 0, y: 0, width: 800, height: 1000))
                    ctx.scaleBy(x: 2, y: 2)
                    page.draw(with: .mediaBox, to: ctx)
                    ctx.flush()
                    if index == 0 { first = (DispatchTime.now().uptimeNanoseconds - start) / 1000 }
                    let pixels = ctx.data!.assumingMemoryBound(to: UInt8.self)
                    precondition(stride(from: 120, to: 680, by: 16).contains {
                        pixels[(720 * 800 + $0) * 4] < 180
                    }, "Missing scan")
                }
            }
            let all = (DispatchTime.now().uptimeNanoseconds - start) / 1000
            print("pass=\(pass) first_us=\(first) all_us=\(all)")
        }
    }
}

for path in CommandLine.arguments.dropFirst() {
    let url = URL(fileURLWithPath: path)
    switch url.lastPathComponent {
    case "signed.pdf": checkReview(url, reviewed: false)
    case "reviewed.pdf": checkReview(url, reviewed: true)
    case "mixed-source.pdf": checkMixed(url.deletingLastPathComponent())
    case "Ashina-120-pages.pdf": measure(try Data(contentsOf: url))
    default: fatalError("Unexpected test file")
    }
}
