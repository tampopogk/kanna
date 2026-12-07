import AppKit

public enum ScrollRoute: Equatable, Sendable {
    case page
    case side

    public static func of(dx: CGFloat, dy: CGFloat, slides: Bool) -> ScrollRoute? {
        guard slides else { return .page }
        if dx == 0, dy == 0 { return nil }
        return abs(dx) > abs(dy) ? .side : .page
    }
}

@MainActor
public final class SideScrollView: NSScrollView {
    static let gap: TimeInterval = 0.3
    private var route: ScrollRoute?
    private var last: TimeInterval = 0

    public var slides: Bool {
        guard let documentView else { return false }
        return documentView.frame.width > contentView.bounds.width + 0.5
    }

    public override func scrollWheel(with event: NSEvent) {
        let starts = event.phase.contains(.began) || event.phase.contains(.mayBegin) || event.momentumPhase.contains(.began)
            || (event.phase.isEmpty && event.momentumPhase.isEmpty) || event.timestamp - last > Self.gap
        last = event.timestamp
        if starts || route == nil {
            route = ScrollRoute.of(dx: event.scrollingDeltaX, dy: event.scrollingDeltaY, slides: slides)
        }
        if route == .side {
            super.scrollWheel(with: event)
        } else if let page = enclosingScrollView {
            page.scrollWheel(with: event)
        } else {
            nextResponder?.scrollWheel(with: event)
        }
        if event.phase.contains(.ended) || event.phase.contains(.cancelled)
            || event.momentumPhase.contains(.ended) || event.momentumPhase.contains(.cancelled) {
            route = nil
        }
    }
}
