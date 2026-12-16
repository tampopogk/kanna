import AppKit
import Testing
@testable import KannaWindows

private final class Flipped: NSView {
    override var isFlipped: Bool { true }
}

private final class Page: NSScrollView {
    var got = 0
    override func scrollWheel(with event: NSEvent) {
        got += 1
        super.scrollWheel(with: event)
    }
}

private let began: Int64 = 1
private let changed: Int64 = 2
private let ended: Int64 = 4
private let momentumGoes: Int64 = 2
private let momentumEnded: Int64 = 3

@MainActor
private final class Stage {
    let window: NSWindow
    let page = Page(frame: NSRect(x: 0, y: 0, width: 300, height: 200))
    let holder: SideScrollView

    init(tableWidth: CGFloat) {
        _ = NSApplication.shared
        window = NSWindow(contentRect: NSRect(x: -20000, y: -20000, width: 300, height: 200), styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        let document = Flipped(frame: NSRect(x: 0, y: 0, width: 300, height: 1000))
        page.documentView = document
        page.hasVerticalScroller = true
        holder = SideScrollView(frame: NSRect(x: 0, y: 340, width: 300, height: 120))
        holder.hasHorizontalScroller = tableWidth > 300
        holder.verticalScrollElasticity = .none
        holder.documentView = Flipped(frame: NSRect(x: 0, y: 0, width: tableWidth, height: 120))
        document.addSubview(holder)
        window.contentView = page
        window.orderBack(nil)
        page.contentView.scroll(to: NSPoint(x: 0, y: 300))
        page.reflectScrolledClipView(page.contentView)
    }

    var tableLeft: CGFloat { holder.contentView.bounds.origin.x }
    var overTable: Bool {
        page.hitTest(page.convert(spot, from: nil)).map { $0.isDescendant(of: holder) } ?? false
    }

    private var spot: NSPoint {
        let visible = holder.convert(holder.bounds, to: nil)
        return NSPoint(x: visible.midX, y: visible.midY)
    }

    func scroll(dx: CGFloat = 0, dy: CGFloat = 0, phase: Int64 = 0, momentum: Int64 = 0, at time: TimeInterval = 0) {
        window.sendEvent(wheel(dx: dx, dy: dy, phase: phase, momentum: momentum, at: time))
    }

    func deliver(dx: CGFloat = 0, dy: CGFloat = 0, phase: Int64 = 0, momentum: Int64 = 0, at time: TimeInterval = 0) {
        holder.scrollWheel(with: wheel(dx: dx, dy: dy, phase: phase, momentum: momentum, at: time))
    }

    private func wheel(dx: CGFloat, dy: CGFloat, phase: Int64, momentum: Int64, at time: TimeInterval) -> NSEvent {
        let event = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2, wheel1: Int32(dy), wheel2: Int32(dx), wheel3: 0)!
        event.location = CGPoint(x: spot.x, y: (NSScreen.screens.first?.frame.height ?? 0) - spot.y)
        event.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
        event.setIntegerValueField(.scrollWheelEventScrollPhase, value: phase)
        event.setIntegerValueField(.scrollWheelEventMomentumPhase, value: momentum)
        event.timestamp = CGEventTimestamp(time * 1_000_000_000)
        return NSEvent(cgEvent: event)!
    }

    func close() { window.close() }
}

@MainActor
struct SideScrollViewTests {
    @Test func theEventsLandOnTheTable() {
        let stage = Stage(tableWidth: 600)
        #expect(stage.overTable)
        stage.close()
    }

    @Test func verticalWheelOverAWideTableGoesToThePage() {
        let stage = Stage(tableWidth: 600)
        stage.scroll(dy: -40)
        #expect(stage.page.got == 1)
        stage.close()
    }

    @Test func verticalWheelOverANarrowTableGoesToThePage() {
        let stage = Stage(tableWidth: 200)
        stage.scroll(dy: 40)
        #expect(stage.page.got == 1)
        stage.close()
    }

    @Test func sidewaysOverAWideTableStaysWithTheTable() {
        let stage = Stage(tableWidth: 600)
        stage.scroll(dx: -60)
        #expect(stage.page.got == 0)
        stage.close()
    }

    @Test func sidewaysOverANarrowTableGoesToThePage() {
        let stage = Stage(tableWidth: 200)
        stage.scroll(dx: -60)
        #expect(stage.page.got == 1)
        #expect(stage.tableLeft == 0)
        stage.close()
    }

    @Test func aDiagonalGestureKeepsTheDirectionItStartedIn() {
        let stage = Stage(tableWidth: 600)
        stage.scroll(dx: -2, dy: -10, phase: began, at: 1)
        stage.scroll(dx: -12, dy: -3, phase: changed, at: 1.01)
        stage.scroll(dx: -12, dy: -3, phase: ended, at: 1.02)
        #expect(stage.page.got == 3)

        stage.scroll(dx: -10, dy: -2, phase: began, at: 2)
        stage.scroll(dx: -3, dy: -12, phase: changed, at: 2.01)
        stage.scroll(phase: ended, at: 2.02)
        #expect(stage.page.got == 3)
        stage.close()
    }

    @Test func momentumArrivingOverATableGoesToThePage() {
        let stage = Stage(tableWidth: 600)
        stage.deliver(dx: -1, dy: -30, momentum: momentumGoes, at: 1)
        stage.deliver(dx: -1, dy: -20, momentum: momentumGoes, at: 1.016)
        stage.deliver(momentum: momentumEnded, at: 1.032)
        #expect(stage.page.got == 3)
        stage.close()
    }

    @Test func routeFollowsTheMainDirection() {
        #expect(ScrollRoute.of(dx: 5, dy: 4, slides: true) == .side)
        #expect(ScrollRoute.of(dx: 4, dy: 4, slides: true) == .page)
        #expect(ScrollRoute.of(dx: 9, dy: 0, slides: false) == .page)
        #expect(ScrollRoute.of(dx: 0, dy: 0, slides: true) == nil)
    }
}
