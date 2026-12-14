// Records one window of a process with ScreenCaptureKit:
//   rec <pid> <seconds> <out.mov> [title-substring]
// Prints "first-frame <unix ms>" when the first frame is written.
import AppKit
import AVFoundation
import CoreMedia
import Foundation
import ScreenCaptureKit

_ = NSApplication.shared
_ = CGMainDisplayID()
let args = CommandLine.arguments
let pid = Int32(args[1])!
let seconds = Double(args[2])!
let out = URL(fileURLWithPath: args[3])

final class Sink: NSObject, SCStreamOutput {
    let writer: AVAssetWriter
    let input: AVAssetWriterInput
    var started = false
    init(w: Int, h: Int) throws {
        try? FileManager.default.removeItem(at: out)
        writer = try AVAssetWriter(outputURL: out, fileType: .mov)
        input = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264,
            AVVideoWidthKey: w, AVVideoHeightKey: h,
            AVVideoCompressionPropertiesKey: [AVVideoAverageBitRateKey: 24_000_000],
        ])
        input.expectsMediaDataInRealTime = true
        writer.add(input)
    }
    func stream(_ s: SCStream, didOutputSampleBuffer sb: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, sb.isValid,
              let att = (CMSampleBufferGetSampleAttachmentsArray(sb, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]])?.first,
              let raw = att[.status] as? Int, SCFrameStatus(rawValue: raw) == .complete else { return }
        if !started {
            writer.startWriting()
            writer.startSession(atSourceTime: sb.presentationTimeStamp)
            started = true
            print("first-frame \(Int(Date().timeIntervalSince1970 * 1000))"); fflush(stdout)
        }
        if input.isReadyForMoreMediaData { input.append(sb) }
    }
}

let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
let titled = args.count > 4 ? args[4] : ""
guard let win = content.windows.filter({ $0.owningApplication?.processID == pid && $0.isOnScreen && (titled.isEmpty || ($0.title ?? "").contains(titled)) }).max(by: { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }) else {
    print("no window for pid \(pid)"); exit(1)
}
let filter = SCContentFilter(desktopIndependentWindow: win)
let cfg = SCStreamConfiguration()
let scale = 2.0
cfg.width = Int(win.frame.width * scale); cfg.height = Int(win.frame.height * scale)
cfg.minimumFrameInterval = CMTime(value: 1, timescale: 60)
cfg.showsCursor = false
cfg.queueDepth = 6
let sink = try Sink(w: cfg.width, h: cfg.height)
let stream = SCStream(filter: filter, configuration: cfg, delegate: nil)
try stream.addStreamOutput(sink, type: .screen, sampleHandlerQueue: DispatchQueue(label: "rec"))
try await stream.startCapture()
print("size \(cfg.width)x\(cfg.height)"); fflush(stdout)
// Stop after `seconds`, or earlier on SIGTERM / SIGINT.
var stop = false
signal(SIGTERM, SIG_IGN); signal(SIGINT, SIG_IGN)
let sources = [SIGTERM, SIGINT].map { sig -> DispatchSourceSignal in
    let src = DispatchSource.makeSignalSource(signal: sig, queue: .main)
    src.setEventHandler { stop = true }
    src.resume()
    return src
}
let began = Date()
while !stop && Date().timeIntervalSince(began) < seconds {
    try await Task.sleep(nanoseconds: 100_000_000)
}
_ = sources
try await stream.stopCapture()
sink.input.markAsFinished()
await sink.writer.finishWriting()
print("done \(sink.writer.status.rawValue)")
