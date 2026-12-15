#!/usr/bin/env bash
set -u
mkdir -p /tmp/probe9
cat > /tmp/probe9/p9.swift <<'EOF'
import CoreGraphics
import CoreMedia
import Foundation
import Darwin
import ScreenCaptureKit

func run(_ name: String, _ body: () -> Void) {
  let t0 = Date()
  body()
  print("\(name): \(Date().timeIntervalSince(t0))s")
}
run("mach_wait_until") {
  let start = mach_absolute_time()
  var info = mach_timebase_info_data_t()
  mach_timebase_info(&info)
  let intervalNs = UInt64(16_667_000)
  let ticksPerNs = Double(info.denom) / Double(info.numer)
  for i in 1...60 {
    let target = start + UInt64(Double(intervalNs * UInt64(i)) * ticksPerNs)
    mach_wait_until(target)
  }
}
run("nanosleep") {
  for _ in 0..<60 {
    var ts = timespec(tv_sec: 0, tv_nsec: 16_667_000)
    nanosleep(&ts, nil)
  }
}
run("thread_sleep") {
  for _ in 0..<60 {
    Thread.sleep(forTimeInterval: 16.667 / 1000.0)
  }
}

final class Out: NSObject, SCStreamOutput {
  var frames = 0
  var complete = 0
  func stream(_ stream: SCStream, didOutputSampleBuffer sb: CMSampleBuffer, of type: SCStreamOutputType) {
    guard type == .screen, sb.isValid else { return }
    frames += 1
    if let a = CMSampleBufferGetSampleAttachmentsArray(sb, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
       let raw = a.first?[.status] as? Int, SCFrameStatus(rawValue: raw) == .complete { complete += 1 }
  }
}

func capture(_ label: String, jiggle: Bool) {
  let sem = DispatchSemaphore(value: 0)
  Task {
    do {
      let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
      guard let display = content.displays.first else { print("no display"); sem.signal(); return }
      let filter = SCContentFilter(display: display, excludingWindows: [])
      let cfg = SCStreamConfiguration()
      cfg.width = display.width
      cfg.height = display.height
      cfg.minimumFrameInterval = CMTime(value: 1, timescale: 60)
      cfg.showsCursor = false
      cfg.queueDepth = 6
      let out = Out()
      let stream = SCStream(filter: filter, configuration: cfg, delegate: nil)
      try stream.addStreamOutput(out, type: .screen, sampleHandlerQueue: DispatchQueue(label: "cap"))
      let start = Date()
      try await stream.startCapture()
      var timer: DispatchSourceTimer?
      if jiggle {
        let t = DispatchSource.makeTimerSource(queue: DispatchQueue.global())
        t.schedule(deadline: .now(), repeating: .milliseconds(16))
        final class Flip { var value = false }
        let flip = Flip()
        t.setEventHandler {
          flip.value.toggle()
          CGWarpMouseCursorPosition(CGPoint(x: 500 + (flip.value ? 1 : 0), y: 400))
        }
        t.resume()
        timer = t
      }
      try await Task.sleep(nanoseconds: 1_000_000_000)
      timer?.cancel()
      try await stream.stopCapture()
      print("\(label): frames=\(out.frames) complete=\(out.complete) elapsed=\(Date().timeIntervalSince(start))")
    } catch {
      print("\(label) error: \(error)")
    }
    sem.signal()
  }
  sem.wait()
}
capture("capture-static", jiggle: false)
capture("capture-jiggle", jiggle: true)
EOF
swiftc /tmp/probe9/p9.swift -o /tmp/probe9/p9 2>&1 | head -20
/tmp/probe9/p9
echo "== footprint -f bytes =="
footprint -p $$ -f bytes 2>&1 | head -6
echo "== footprint -j =="
footprint -j /tmp/probe9/fp.json -p $$ 2>&1 | head -4
head -c 600 /tmp/probe9/fp.json 2>/dev/null; echo
