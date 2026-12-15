#!/usr/bin/env bash
set -u
mkdir -p /tmp/probe9
cat > /tmp/probe9/p9.swift <<'EOF'
import CoreGraphics
import Foundation
import AppKit

func run(_ name: String, _ body: () -> Void) {
  let t0 = Date()
  body()
  print("\(name): \(Date().timeIntervalSince(t0))s")
}
let point = CGPoint(x: 500, y: 400)
CGWarpMouseCursorPosition(point)
usleep(100_000)
for (label, tap) in [("hid", CGEventTapLocation.cghidEventTap), ("session", .cgSessionEventTap), ("annotated", .cgAnnotatedSessionEventTap)] {
  run("scroll-\(label)") {
    for _ in 0..<60 {
      let e = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: -40, wheel2: 0, wheel3: 0)
      e?.post(tap: tap)
      usleep(16_667)
    }
  }
}
run("scroll-noevent") {
  for _ in 0..<60 { usleep(16_667) }
}
run("event-create-only") {
  for _ in 0..<60 {
    _ = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: -40, wheel2: 0, wheel3: 0)
  }
}
run("post-only") {
  let e = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: -40, wheel2: 0, wheel3: 0)
  for _ in 0..<60 {
    e?.post(tap: .cghidEventTap)
  }
}
run("post-only-sleep") {
  let e = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: -40, wheel2: 0, wheel3: 0)
  for _ in 0..<60 {
    e?.post(tap: .cghidEventTap)
    usleep(16_667)
  }
}
EOF
swiftc /tmp/probe9/p9.swift -o /tmp/probe9/p9 2>&1 | head -20
/tmp/probe9/p9
echo "== footprint pid $$ =="
footprint -p $$ 2>&1 | head -80
echo "== footprint exit $? =="
footprint -h 2>&1 | head -20
