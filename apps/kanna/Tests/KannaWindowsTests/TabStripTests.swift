import CoreGraphics
import Testing
@testable import KannaWindows

struct TabStripTests {
    let start: CGFloat = 8

    func tabs(_ labels: [CGFloat]) -> [TabStrip.Tab] { labels.map { TabStrip.Tab(label: $0) } }

    @Test func tabsThatFitKeepTheirNaturalWidths() {
        let strip = TabStrip(tabs: tabs([40, 90, 150]), start: start, width: 1000)
        #expect(strip.labels == [40, 90, 150])
        #expect(!strip.overflow)
        #expect(strip.xs == [0, 76, 202])
        #expect(strip.plusX == start + strip.content + 4)
    }

    @Test func theWidestNamesShrinkFirst() {
        let strip = TabStrip(tabs: tabs([40, 100, 220, 220]), start: start, width: 600)
        #expect(!strip.overflow)
        #expect(strip.labels[0] == 40)
        #expect(strip.labels[2] == strip.labels[3])
        #expect(strip.labels[2] < 220 && strip.labels[2] >= TabStrip.minLabel)
        #expect(strip.content <= 600 - start - TabStrip.plus)
        #expect(strip.maxOffset == 0)
    }

    @Test func pastTheMinimumTheBarScrolls() {
        let strip = TabStrip(tabs: tabs(Array(repeating: 120, count: 30)), start: start, width: 500)
        #expect(strip.overflow)
        #expect(strip.labels.allSatisfy { $0 == TabStrip.minLabel })
        #expect(strip.viewport == 500 - start - TabStrip.plus - TabStrip.list)
        #expect(strip.maxOffset > 0)
        #expect(strip.plusX + TabStrip.plus - 4 <= 500)
    }

    @Test func aPillKeepsItsRoomWhenTheNameShrinks() {
        let strip = TabStrip(tabs: [TabStrip.Tab(label: 200, extra: 60)] + tabs(Array(repeating: 200, count: 10)), start: start, width: 400)
        #expect(strip.widths[0] == TabStrip.minLabel + TabStrip.chrome + 60)
    }

    @Test func revealScrollsTheTabFullyIntoViewClearOfTheFade() {
        let strip = TabStrip(tabs: tabs(Array(repeating: 100, count: 30)), start: start, width: 500)
        for i in [0, 7, 15, 29, 3] {
            let offset = strip.reveal(i, from: 0)
            #expect(strip.shows(i, at: offset))
        }
        let middle = strip.reveal(15, from: 0)
        #expect(strip.xs[15] + strip.widths[15] + TabStrip.fade <= middle + strip.viewport + 0.5)
        #expect(strip.reveal(0, from: middle) == 0)
        #expect(strip.reveal(29, from: 0) == strip.maxOffset)
    }

    @Test func revealLeavesAVisibleTabWhereItIs() {
        let strip = TabStrip(tabs: tabs(Array(repeating: 100, count: 30)), start: start, width: 500)
        let offset = strip.reveal(10, from: 0)
        #expect(strip.reveal(9, from: offset) == offset)
    }

    @Test func everyTabIsReachableByScrolling() {
        let strip = TabStrip(tabs: tabs((0..<30).map { CGFloat(40 + $0 * 7) }), start: start, width: 420)
        var offset: CGFloat = 0, seen = Set<Int>()
        while true {
            for i in strip.xs.indices where strip.shows(i, at: offset) { seen.insert(i) }
            let next = strip.scrolled(offset, by: 40)
            if next == offset { break }
            offset = next
        }
        #expect(seen == Set(0..<30))
    }

    @Test func scrollingStopsAtEachEnd() {
        let strip = TabStrip(tabs: tabs(Array(repeating: 100, count: 30)), start: start, width: 500)
        #expect(strip.scrolled(0, by: -50) == 0)
        #expect(strip.scrolled(strip.maxOffset, by: 50) == strip.maxOffset)
        #expect(strip.hidden(at: 0) == (left: false, right: true))
        #expect(strip.hidden(at: strip.maxOffset) == (left: true, right: false))
    }

    @Test func aWiderBarClampsTheOffset() {
        let narrow = TabStrip(tabs: tabs(Array(repeating: 100, count: 12)), start: start, width: 900)
        let wide = TabStrip(tabs: tabs(Array(repeating: 100, count: 12)), start: start, width: 1600)
        #expect(wide.clamp(narrow.maxOffset) == 0)
    }

    @Test func aGapOpensAtItsIndexAndTheDraggedTabLeavesNoHole() {
        let strip = TabStrip(tabs: tabs([60, 60, 60]), hidden: 0, gap: TabStrip.Gap(index: 1, width: 94), start: start, width: 1000)
        #expect(strip.xs[1] == 0)
        #expect(strip.gapX == 96)
        #expect(strip.xs[2] == 192)
        let end = TabStrip(tabs: tabs([60, 60]), gap: TabStrip.Gap(index: 2, width: 50), start: start, width: 1000)
        #expect(end.gapX == 192)
        #expect(end.content == 244)
    }

    @Test func draggingNearAnEdgeScrollsThatWay() {
        let strip = TabStrip(tabs: tabs(Array(repeating: 100, count: 30)), start: start, width: 500)
        #expect(strip.edgeSpeed(at: start + strip.viewport / 2) == 0)
        #expect(strip.edgeSpeed(at: start + 2) < 0)
        #expect(strip.edgeSpeed(at: start + strip.viewport - 2) > 0)
        #expect(strip.edgeSpeed(at: 490) == TabStrip.edgeSpeed)
        let fits = TabStrip(tabs: tabs([60]), start: start, width: 500)
        #expect(fits.edgeSpeed(at: start + 1) == 0)
    }

    @Test func pinnedPagesTakeTheirRoomFirst() {
        let strip = TabStrip(tabs: tabs(Array(repeating: 100, count: 8)), start: 420, width: 900)
        #expect(strip.overflow)
        #expect(strip.viewport == 900 - 420 - TabStrip.plus - TabStrip.list)
    }
}
