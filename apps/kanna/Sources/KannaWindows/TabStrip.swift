import CoreGraphics

public struct TabStrip: Equatable, Sendable {
    public static let minLabel: CGFloat = 64
    public static let maxLabel: CGFloat = 220
    public static let chrome: CGFloat = 34
    public static let spacing: CGFloat = 2
    public static let plus: CGFloat = 30
    public static let list: CGFloat = 24
    public static let fade: CGFloat = 28
    public static let edgeSpeed: CGFloat = 900

    public struct Tab: Equatable, Sendable {
        public let label: CGFloat
        public let extra: CGFloat

        public init(label: CGFloat, extra: CGFloat = 0) {
            self.label = label
            self.extra = extra
        }
    }

    public struct Gap: Equatable, Sendable {
        public let index: Int
        public let width: CGFloat

        public init(index: Int, width: CGFloat) {
            self.index = index
            self.width = width
        }
    }

    public let labels: [CGFloat]
    public let xs: [CGFloat]
    public let widths: [CGFloat]
    public let gapX: CGFloat?
    public let content: CGFloat
    public let start: CGFloat
    public let viewport: CGFloat
    public let overflow: Bool

    public init(tabs: [Tab], hidden: Int? = nil, gap: Gap? = nil, start: CGFloat, width: CGFloat) {
        let shown = tabs.indices.filter { $0 != hidden }
        let fixed = shown.reduce(gap.map { $0.width + Self.spacing } ?? 0) { $0 + tabs[$1].extra + Self.chrome + Self.spacing }
        func total(_ cap: CGFloat) -> CGFloat { shown.reduce(fixed) { $0 + min(tabs[$1].label, cap) } }
        let room = max(0, width - start - Self.plus)
        var cap = Self.maxLabel
        var overflow = false
        if total(cap) > room {
            if total(Self.minLabel) > room {
                cap = Self.minLabel
                overflow = true
            } else {
                var low = Self.minLabel, high = Self.maxLabel
                for _ in 0..<24 {
                    let middle = (low + high) / 2
                    if total(middle) <= room { low = middle } else { high = middle }
                }
                cap = low.rounded(.down)
            }
        }
        var labels: [CGFloat] = [], xs: [CGFloat] = [], widths: [CGFloat] = []
        var x: CGFloat = 0, placed = 0, gapX: CGFloat?
        for i in tabs.indices {
            let label = min(tabs[i].label, cap)
            labels.append(label)
            widths.append(label + Self.chrome + tabs[i].extra)
            if i == hidden {
                xs.append(x)
                continue
            }
            if let gap, placed == gap.index {
                gapX = x
                x += gap.width + Self.spacing
            }
            xs.append(x)
            x += widths[i] + Self.spacing
            placed += 1
        }
        if let gap, gap.index >= placed, gapX == nil {
            gapX = x
            x += gap.width + Self.spacing
        }
        self.labels = labels
        self.xs = xs
        self.widths = widths
        self.gapX = gapX
        self.content = x
        self.start = start
        self.overflow = overflow
        self.viewport = overflow ? max(0, room - Self.list) : min(x, room)
    }

    public var listX: CGFloat { start + viewport + Self.spacing }
    public var plusX: CGFloat { start + viewport + (overflow ? Self.list : 0) + 4 }
    public var maxOffset: CGFloat { max(0, content - Self.spacing - viewport) }

    public func clamp(_ offset: CGFloat) -> CGFloat { min(max(offset, 0), maxOffset) }

    public func reveal(_ index: Int, from offset: CGFloat) -> CGFloat {
        guard xs.indices.contains(index) else { return clamp(offset) }
        let inset = overflow ? Self.fade : 0
        let left = xs[index] - (index == 0 ? 0 : inset)
        let right = xs[index] + widths[index] + (index == xs.count - 1 ? 0 : inset)
        var offset = offset
        if right > offset + viewport { offset = right - viewport }
        if left < offset { offset = left }
        return clamp(offset)
    }

    public func shows(_ index: Int, at offset: CGFloat) -> Bool {
        guard xs.indices.contains(index) else { return false }
        return xs[index] >= offset - 0.5 && xs[index] + widths[index] <= offset + viewport + 0.5
    }

    public func hidden(at offset: CGFloat) -> (left: Bool, right: Bool) {
        (offset > 0.5, offset < maxOffset - 0.5)
    }

    public func scrolled(_ offset: CGFloat, by delta: CGFloat) -> CGFloat { clamp(offset + delta) }

    public func edgeSpeed(at x: CGFloat) -> CGFloat {
        guard overflow else { return 0 }
        let left = start + Self.fade - x, right = x - (start + viewport - Self.fade)
        if left > 0 { return -Self.edgeSpeed * min(left / Self.fade, 1) }
        if right > 0 { return Self.edgeSpeed * min(right / Self.fade, 1) }
        return 0
    }
}
