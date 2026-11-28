// wincap <pid> <seconds> <out.mp4>: records one app's largest window, and only that window, to
// MP4 with ScreenCaptureKit, so whatever floats above it (a call, a notification) is never in
// the picture. For scripts/demo.ts. Needs the Screen Recording permission.
import AppKit
import Foundation
import ScreenCaptureKit

// A connection to the window server first: ScreenCaptureKit needs one, and a bare tool has none.
_ = NSApplication.shared

final class Done: NSObject, SCRecordingOutputDelegate {
    let sema = DispatchSemaphore(value: 0)
    func recordingOutputDidFinishRecording(_ r: SCRecordingOutput) { sema.signal() }
    func recordingOutput(_ r: SCRecordingOutput, didFailWithError e: Error) {
        FileHandle.standardError.write("wincap: \(e)\n".data(using: .utf8)!)
        sema.signal()
    }
}

let args = CommandLine.arguments
guard args.count == 4, let pid = Int32(args[1]), let secs = Double(args[2]) else {
    FileHandle.standardError.write("usage: wincap <pid> <seconds> <out.mp4>\n".data(using: .utf8)!)
    exit(2)
}
let out = URL(fileURLWithPath: args[3])
try? FileManager.default.removeItem(at: out)

let sema = DispatchSemaphore(value: 0)
var failure: String?
let done = Done()
var keep: [AnyObject] = []
Task {
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        guard let win = content.windows.filter({ $0.owningApplication?.processID == pid && $0.windowLayer == 0 && $0.frame.width > 100 && $0.isOnScreen }).max(by: { $0.frame.width * $0.frame.height < $1.frame.width * $1.frame.height }) else {
            failure = "no window for pid \(pid)"
            sema.signal()
            return
        }
        let filter = SCContentFilter(desktopIndependentWindow: win)
        let cfg = SCStreamConfiguration()
        let scale = CGFloat(filter.pointPixelScale)
        // H.264 wants even dimensions.
        cfg.width = Int(win.frame.width * scale) / 2 * 2
        cfg.height = Int(win.frame.height * scale) / 2 * 2
        cfg.minimumFrameInterval = CMTime(value: 1, timescale: 60)
        cfg.showsCursor = false
        cfg.capturesAudio = false
        let stream = SCStream(filter: filter, configuration: cfg, delegate: nil)
        let rc = SCRecordingOutputConfiguration()
        rc.outputURL = out
        rc.outputFileType = .mp4
        rc.videoCodecType = .h264
        let rec = SCRecordingOutput(configuration: rc, delegate: done)
        keep = [stream, rec]
        try stream.addRecordingOutput(rec)
        try await stream.startCapture()
        try await Task.sleep(nanoseconds: UInt64(secs * 1_000_000_000))
        try await stream.stopCapture()
    } catch {
        failure = "\(error)"
    }
    sema.signal()
}
// Keep the main run loop turning while the capture runs (ScreenCaptureKit calls back on it).
while sema.wait(timeout: .now()) == .timedOut {
    RunLoop.main.run(until: Date().addingTimeInterval(0.05))
}
if failure == nil {
    let until = Date().addingTimeInterval(5)
    while done.sema.wait(timeout: .now()) == .timedOut && Date() < until {
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
    }
}
_ = keep
if let f = failure {
    FileHandle.standardError.write("wincap: \(f)\n".data(using: .utf8)!)
    exit(1)
}
