// Screen, input and process helpers for the macOS benchmark.
// Built once on the runner with swiftc; see scripts/benchmark/macos.mjs.
import AppKit
import CoreGraphics
import CoreMedia
import Darwin
import Foundation
import ScreenCaptureKit

func fail(_ message: String) -> Never {
  FileHandle.standardError.write((message + "\n").data(using: .utf8)!)
  exit(1)
}

func number(_ args: [String], _ index: Int) -> Double {
  guard index < args.count, let value = Double(args[index]) else { fail("bad number at \(index)") }
  return value
}

func emit(_ line: String) {
  FileHandle.standardOutput.write((line + "\n").data(using: .utf8)!)
}

var timebase: mach_timebase_info_data_t = {
  var info = mach_timebase_info_data_t()
  mach_timebase_info(&info)
  return info
}()

func waitMilliseconds(_ milliseconds: Double) {
  let nanoseconds = milliseconds * 1_000_000
  let ticks = UInt64(nanoseconds * Double(timebase.denom) / Double(timebase.numer))
  mach_wait_until(mach_absolute_time() + ticks)
}

final class HashOutput: NSObject, SCStreamOutput {
  let region: CGRect
  var frames = 0
  var completeFrames = 0

  init(region: CGRect) {
    self.region = region
  }

  func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
    guard type == .screen, sample.isValid else { return }
    frames += 1
    guard let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
          let raw = attachments.first?[.status] as? Int,
          SCFrameStatus(rawValue: raw) == .complete else { return }
    guard let image = CMSampleBufferGetImageBuffer(sample) else { return }
    completeFrames += 1
    CVPixelBufferLockBaseAddress(image, .readOnly)
    defer { CVPixelBufferUnlockBaseAddress(image, .readOnly) }
    let width = CVPixelBufferGetWidth(image)
    let height = CVPixelBufferGetHeight(image)
    let rowBytes = CVPixelBufferGetBytesPerRow(image)
    guard let base = CVPixelBufferGetBaseAddress(image)?.assumingMemoryBound(to: UInt8.self) else { return }
    let x0 = max(0, Int(region.minX))
    let y0 = max(0, Int(region.minY))
    let x1 = min(width, Int(region.maxX))
    let y1 = min(height, Int(region.maxY))
    var hash: UInt64 = 1469598103934665603
    if x1 > x0 && y1 > y0 {
      for y in stride(from: y0, to: y1, by: 4) {
        let row = base + y * rowBytes
        for x in stride(from: x0, to: x1, by: 4) {
          let offset = x * 4
          hash ^= UInt64(row[offset])
          hash &*= 1099511628211
          hash ^= UInt64(row[offset + 1])
          hash &*= 1099511628211
          hash ^= UInt64(row[offset + 2])
          hash &*= 1099511628211
        }
      }
    }
    let ts = Date().timeIntervalSince1970
    emit(String(format: "f %.6f %016llx", ts, hash))
  }
}

func streamCommand(_ args: [String]) {
  let duration = number(args, 0)
  let region: CGRect
  if args.count >= 5 {
    region = CGRect(x: number(args, 1), y: number(args, 2), width: number(args, 3), height: number(args, 4))
  } else {
    let display = CGMainDisplayID()
    region = CGRect(x: 0, y: 0, width: CGDisplayPixelsWide(display), height: CGDisplayPixelsHigh(display))
  }
  let semaphore = DispatchSemaphore(value: 0)
  Task {
    do {
      let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
      guard let display = content.displays.first else { fail("no display") }
      let filter = SCContentFilter(display: display, excludingWindows: [])
      let config = SCStreamConfiguration()
      config.width = display.width
      config.height = display.height
      config.minimumFrameInterval = CMTime(value: 1, timescale: 60)
      config.showsCursor = false
      config.queueDepth = 6
      let output = HashOutput(region: region)
      let stream = SCStream(filter: filter, configuration: config, delegate: nil)
      try stream.addStreamOutput(output, type: .screen, sampleHandlerQueue: DispatchQueue(label: "bench.capture"))
      try await stream.startCapture()
      emit(String(format: "start %.6f %d %d", Date().timeIntervalSince1970, display.width, display.height))
      try await Task.sleep(nanoseconds: UInt64(duration * 1_000_000_000))
      try await stream.stopCapture()
      emit("end \(output.frames) \(output.completeFrames)")
    } catch {
      emit("error \(error)")
    }
    semaphore.signal()
  }
  semaphore.wait()
}

func clickCommand(_ args: [String]) {
  let point = CGPoint(x: number(args, 0), y: number(args, 1))
  CGWarpMouseCursorPosition(point)
  waitMilliseconds(30)
  CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
  waitMilliseconds(15)
  CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
  waitMilliseconds(25)
  CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
}

func scrollCommand(_ args: [String]) {
  let point = CGPoint(x: number(args, 0), y: number(args, 1))
  let delta = Int32(args[2]) ?? 0
  let count = Int(args[3]) ?? 1
  let intervalUs = args.count > 4 ? UInt32(number(args, 4) * 1_000_000) : 16_667
  CGWarpMouseCursorPosition(point)
  CGEvent(mouseEventSource: nil, mouseType: .mouseMoved, mouseCursorPosition: point, mouseButton: .left)?.post(tap: .cghidEventTap)
  waitMilliseconds(50)
  emit(String(format: "scrollStart %.6f", Date().timeIntervalSince1970))
  let intervalNanoseconds = Double(intervalUs) * 1000
  let intervalTicks = UInt64(intervalNanoseconds * Double(timebase.denom) / Double(timebase.numer))
  let start = mach_absolute_time()
  for index in 0..<count {
    CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: delta, wheel2: 0, wheel3: 0)?.post(tap: .cghidEventTap)
    mach_wait_until(start + UInt64(index + 1) * intervalTicks)
  }
  emit(String(format: "scrollEnd %.6f", Date().timeIntervalSince1970))
}

func dragCommand(_ args: [String]) {
  let from = CGPoint(x: number(args, 0), y: number(args, 1))
  let to = CGPoint(x: number(args, 2), y: number(args, 3))
  CGWarpMouseCursorPosition(from)
  waitMilliseconds(40)
  CGEvent(mouseEventSource: nil, mouseType: .leftMouseDown, mouseCursorPosition: from, mouseButton: .left)?.post(tap: .cghidEventTap)
  waitMilliseconds(30)
  CGEvent(mouseEventSource: nil, mouseType: .leftMouseDragged, mouseCursorPosition: to, mouseButton: .left)?.post(tap: .cghidEventTap)
  waitMilliseconds(30)
  CGEvent(mouseEventSource: nil, mouseType: .leftMouseUp, mouseCursorPosition: to, mouseButton: .left)?.post(tap: .cghidEventTap)
}

func screensCommand(_ args: [String]) {
  let element = NSScreen.main
  let display = CGMainDisplayID()
  emit("display \(display) \(CGDisplayPixelsWide(display))x\(CGDisplayPixelsHigh(display))")
  if let mode = CGDisplayCopyDisplayMode(display) {
    emit("mode \(mode.width)x\(mode.height) refresh=\(mode.refreshRate)")
  }
  if let screen = element {
    emit("screen \(screen.frame.width)x\(screen.frame.height) scale=\(screen.backingScaleFactor)")
  }
  let options: CGWindowListOption = [.optionOnScreenOnly, .excludeDesktopElements]
  if let windows = CGWindowListCopyWindowInfo(options, kCGNullWindowID) as? [[String: Any]] {
    for window in windows {
      let owner = window[kCGWindowOwnerName as String] as? String ?? ""
      let name = window[kCGWindowName as String] as? String ?? ""
      let pid = window[kCGWindowOwnerPID as String] as? Int ?? 0
      let layer = window[kCGWindowLayer as String] as? Int ?? 0
      if let bounds = window[kCGWindowBounds as String] as? [String: Any] {
        let x = bounds["X"] as? Double ?? 0
        let y = bounds["Y"] as? Double ?? 0
        let w = bounds["Width"] as? Double ?? 0
        let h = bounds["Height"] as? Double ?? 0
        if w > 100 && h > 100 {
          emit("window \(pid) \(layer) \(x) \(y) \(w) \(h) \(owner) | \(name)")
        }
      }
    }
  }
}

let arguments = Array(CommandLine.arguments.dropFirst())
guard let command = arguments.first else { fail("usage: benchctl <stream|click|scroll|drag|screens> ...") }
let rest = Array(arguments.dropFirst())
switch command {
case "stream": streamCommand(rest)
case "click": clickCommand(rest)
case "scroll": scrollCommand(rest)
case "drag": dragCommand(rest)
case "screens": screensCommand(rest)
default: fail("unknown command \(command)")
}
