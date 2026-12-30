import AppKit
import GhosttyKit
import KannaDocs
import KannaOverview
import KannaPerf

extension AppController {
    func installCommands() {
        guard debugCommands else { return }
        TerminalDebug.install(commands, runtime: runtime) { [weak self] id in
            guard let self else { throw KannaError("app_gone", "Kanna.app is closing") }
            return try self.terminal(id)
        }
        commands["debug.app"] = { [weak self] args in
            guard let self else { return [:] }
            switch args["appearance"]?.string {
            case "dark": NSApp.appearance = NSAppearance(named: .darkAqua)
            case "light": NSApp.appearance = NSAppearance(named: .aqua)
            default: break
            }
            if args["keyview"]?.bool == true { pickKeyViewsAsActive() }
            var reply: [String: JSON] = [
                "app": "kanna", "pid": .number(Double(ProcessInfo.processInfo.processIdentifier)),
                "bundle": .string(Bundle.main.bundleIdentifier ?? ""),
                "panes": .array(keyWindow.map { WindowController.paneIDs($0["root"] ?? .null).map { .string($0) } } ?? []),
                "windows": .array(controllers.keys.sorted().map { .string($0) }),
                "frames": .object(controllers.mapValues { c in .array([c.window.frame.minX, c.window.frame.minY, c.window.frame.width, c.window.frame.height].map { .number(Double($0)) }) }),
            ]
            if let daemon {
                reply["daemon"] = .string(daemon.socketPath)
                reply["attached"] = .bool(daemon.attached)
            } else {
                reply["socket"] = .string(Self.echoSocketPath)
            }
            return reply
        }
        commands["debug.type"] = { [weak self] args in
            guard let self else { return [:] }
            used()
            if args["focused"]?.bool == true {
                guard let text = args["text"]?.string, let window = keyWindow?["id"]?.string.flatMap({ controllers[$0]?.window }) else {
                    throw KannaError("bad_request", "debug.type needs text and a key window")
                }
                if args["marked"]?.bool == true {
                    guard let client = window.firstResponder as? NSTextInputClient else { throw KannaError("bad_request", "the focused view takes no marked text") }
                    client.setMarkedText(text, selectedRange: NSRange(location: (text as NSString).length, length: 0), replacementRange: NSRange(location: NSNotFound, length: 0))
                    return ["marked": .bool(client.hasMarkedText())]
                }
                let events = SyntheticKey.typing(text, window: window)
                for event in events { window.sendEvent(event) }
                return ["keys": .number(Double(events.count / 2)), "responder": .string(window.firstResponder.map { String(describing: type(of: $0)) } ?? "")]
            }
            let view = try terminal(args["pane"]?.string)
            guard let text = args["text"]?.string, let window = view.window else { throw KannaError("bad_request", "debug.type needs text") }
            if window.firstResponder !== view { window.makeFirstResponder(view) }
            let events = SyntheticKey.typing(text, window: window)
            for event in events { window.sendEvent(event) }
            return ["keys": .number(Double(events.count / 2))]
        }
        commands["debug.key"] = { [weak self] args in try self?.pressKey(args) ?? [:] }
        commands["debug.click"] = { [weak self] args in try self?.click(args) ?? [:] }
        commands["debug.drag"] = { [weak self] args in try await self?.debugDrag(args) ?? [:] }
        commands["debug.menu"] = { [weak self] args in
            guard let self else { return [:] }
            if let title = args["item"]?.string { try choose(menuItem: title) }
            return ["items": .array(menuItems)]
        }
        commands["debug.reopen"] = { _ in
            let reopen = NSAppleEventDescriptor(eventClass: AEEventClass(kCoreEventClass), eventID: AEEventID(kAEReopenApplication),
                                                targetDescriptor: .currentProcess(), returnID: AEReturnID(kAutoGenerateReturnID), transactionID: AETransactionID(kAnyTransactionID))
            _ = try reopen.sendEvent(options: [.noReply], timeout: 5)
            return [:]
        }
        commands["debug.about"] = { _ in
            func lines(_ view: NSView) -> [String] { ((view as? NSTextField).map { [$0.stringValue] } ?? []) + view.subviews.flatMap(lines) }
            let shown = NSApp.windows.filter(\.isVisible).compactMap { $0.contentView.map(lines) }
            return ["lines": .array((shown.first { $0.contains { $0.hasPrefix("Version ") } } ?? []).map { .string($0) })]
        }
        commands["debug.rename"] = { [weak self] args in
            guard let tab = args["tab"]?.string, let title = args["title"]?.string else { throw KannaError("bad_request", "debug.rename needs a tab and a title") }
            self?.layoutCommand("rename-tab", ["tab": .string(tab), "title": .string(title)])
            return ["tab": .string(tab)]
        }
        commands["debug.perf"] = { args in
            if args["reset"]?.bool == true { Perf.reset() }
            let ms = { (value: Double) -> JSON in .number((value * 10).rounded() / 10) }
            let intervals = Perf.stats().map { stats -> JSON in
                ["name": .string(stats.name), "count": .number(Double(stats.count)), "recent": .number(Double(stats.recent)),
                 "p50": ms(stats.p50), "p95": ms(stats.p95), "p99": ms(stats.p99), "max": ms(stats.max), "last": ms(stats.last), "detail": stats.detail.map { .string($0) } ?? .null]
            }
            let hangs = Perf.hangs().reversed().map { hang -> JSON in
                ["at": .string(ISO8601DateFormatter().string(from: hang.at)), "ms": ms(hang.ms),
                 "open": .array(hang.open.map { .string($0) }), "ran": .array(hang.ran.map { .string($0) })]
            }
            return ["intervals": .array(intervals), "hangs": .array(hangs), "open": .array(Perf.open.map { .string($0) })]
        }
        commands["debug.hang"] = { args in
            let ms = args["ms"]?.number ?? 300
            usleep(useconds_t(ms * 1000))
            return ["slept": .number(ms)]
        }
        commands["debug.stats"] = { _ in
            ["pid": .number(Double(ProcessInfo.processInfo.processIdentifier)), "footprint": .number(Double(memoryFootprint()))]
        }
        commands["debug.drop"] = { [weak self] args in
            guard let self else { return [:] }
            let view = try terminal(args["pane"]?.string)
            let pasteboard = NSPasteboard(name: NSPasteboard.Name("dev.kanna.debug-drop.\(UUID().uuidString)"))
            defer { pasteboard.releaseGlobally() }
            pasteboard.clearContents()
            if case .array(let list)? = args["files"] {
                pasteboard.writeObjects(list.compactMap { $0.string.map { NSURL(fileURLWithPath: $0) } })
            } else if let image = args["image"]?.string {
                guard let data = FileManager.default.contents(atPath: image) else { throw KannaError("bad_request", "no such image: \(image)") }
                pasteboard.setData(data, forType: image.lowercased().hasSuffix(".png") ? .png : .tiff)
            } else if let text = args["text"]?.string {
                pasteboard.setString(text, forType: .string)
            } else {
                throw KannaError("bad_request", "debug.drop needs files, image or text")
            }
            return ["dropped": .bool(view.drop(pasteboard))]
        }
        commands["debug.pinch"] = { [weak self] args in try await self?.pinch(args) ?? [:] }
        commands["debug.wheel"] = { [weak self] args in try await self?.wheel(args) ?? [:] }
        commands["debug.text"] = { [weak self] args in
            guard let self else { return [:] }
            let view = try terminal(args["pane"]?.string)
            var reply: [String: JSON] = ["text": .string(view.viewportText())]
            if let surface = view.surface {
                let size = ghostty_surface_size(surface)
                reply["columns"] = .number(Double(size.columns))
                reply["rows"] = .number(Double(size.rows))
            }
            return reply
        }
        commands["debug.view"] = { [weak self] _ in
            guard let self, case .object(var view) = state else { return [:] }
            view["key"] = keyWindow?["id"] ?? .null
            return view
        }
        commands["debug.blank"] = { [weak self] _ in
            let list = { (ids: Set<String>?) -> JSON in .array((ids ?? []).sorted().map { .string($0) }) }
            return ["now": list(self?.blanks), "seen": list(self?.blankSeen)]
        }
        commands["debug.snapshot"] = { [weak self] args in
            guard let self else { return [:] }
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? controllers.keys.sorted().first
            guard let id, let controller = controllers[id], let window = window(id) else { throw KannaError("not_found", "no window \"\(args["window"]?.string ?? "")\"") }
            let shown: [(id: String, view: NSView)] = shownPaneViews(window).map { ($0.id, $0.view.terminal ?? $0.view) }
            var reply = try await Snapshot.run(controller.window, id: id, panes: shown, webs: shown.compactMap { self.contents.web($0.id)?.webView }, tabBar: controller.tabBar, path: args["path"]?.string, marker: args["marker"]?.string)
            if case .array(let list)? = reply["panes"] {
                reply["panes"] = .array(list.map { entry in
                    guard case .object(var fields) = entry, let pane = entry["id"]?.string, let message = panes[pane]?.message else { return entry }
                    fields["notice"] = .string(message)
                    return .object(fields)
                })
            }
            reply["tabs"] = window["tabs"].map { tabs in
                guard case .array(let list) = tabs else { return tabs }
                return .array(list.compactMap { $0["title"] })
            } ?? []
            return reply
        }
        commands["debug.machines"] = { [weak self] _ in
            guard let self, let links else { return [:] }
            let remotes = links.remotes.keys.sorted().map { machine -> JSON in
                let link = links.remotes[machine]
                return ["machine": .string(machine), "attached": .bool(link?.attached == true), "path": links.path(of: machine),
                        "failure": links.failure(of: machine) ?? .null, "daemon": link?.daemonInfo ?? .null,
                        "ports": .object(Dictionary(uniqueKeysWithValues: (links.ports[machine] ?? [:]).map { (String($0.key), JSON.number(Double($0.value))) }))]
            }
            return ["name": links.name.map { .string($0) } ?? .null, "links": .array(remotes)]
        }
        commands["debug.tabbar"] = { [weak self] args in
            guard let self else { return [:] }
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id] else { throw KannaError("not_found", "no window \"\(id)\"") }
            if case .array(let size)? = args["size"], size.count == 2, let width = size[0].number, let height = size[1].number {
                controller.window.setContentSize(NSSize(width: width, height: height))
                controller.window.layoutIfNeeded()
            }
            let bar = controller.tabBar
            if let lines = args["wheel"]?.number, let event = CGEvent(scrollWheelEvent2Source: nil, units: .line, wheelCount: 2, wheel1: 0, wheel2: Int32(lines), wheel3: 0).flatMap(NSEvent.init(cgEvent:)) {
                bar.scrollWheel(with: event)
            }
            if let pick = args["pick"]?.number { bar.pickFromList(Int(pick)) }
            let shape = bar.shape
            let hidden = shape.hidden(at: bar.offset)
            let frame = bar.convert(bar.bounds, to: nil)
            return ["width": .number(Double(bar.bounds.width)), "offset": .number(Double(bar.offset)), "maxOffset": .number(Double(shape.maxOffset)), "overflow": .bool(shape.overflow),
                    "viewport": [.number(Double(shape.start)), .number(Double(shape.start + shape.viewport))], "fades": [.bool(hidden.left), .bool(hidden.right)],
                    "active": bar.activeTab.map { .string($0) } ?? .null, "list": .array(bar.listTitles.map { .string($0) }), "listShown": .bool(bar.listCenter != nil),
                    "plus": [.number(Double(bar.plusCenter.x)), .number(Double(bar.plusCenter.y))], "inWindow": .bool(controller.window.contentView.map { $0.bounds.contains(NSPoint(x: frame.minX + bar.plusCenter.x, y: frame.minY + bar.plusCenter.y)) } ?? false),
                    "tabs": .array(bar.visibleTabs.map { ["id": .string($0.id), "x": .number(Double($0.frame.minX)), "width": .number(Double($0.frame.width)), "label": .number(Double($0.label)), "full": .bool($0.full)] })]
        }
        commands["debug.desk"] = { [weak self] args in
            guard let self else { return [:] }
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id] else { throw KannaError("not_found", "no window \"\(id)\"") }
            if case .array(let size)? = args["size"], size.count == 2, let width = size[0].number, let height = size[1].number {
                controller.window.setContentSize(NSSize(width: width, height: height))
            }
            if let y = args["scroll"]?.number { controller.deskView.scroll(toY: CGFloat(y)) }
            if let minimize = args["minimize"]?.bool {
                if minimize { controller.window.miniaturize(nil) } else { controller.window.deminiaturize(nil) }
            }
            if let still = args["still"] { RowAnimator.stillForTests = still.bool }
            if let later = args["later"]?.number {
                DeskTask.skew = later
                controller.deskView.tick()
                controller.deskStrip.tick()
            }
            let page = controller.deskView
            let scrolled: JSON = ["top": .number(Double(page.scrollTop)), "height": .number(Double(page.contentHeight)),
                                  "visible": .number(Double(page.visibleHeight)), "shelf": .array(page.visibleShelf.map { .string($0) }), "blocked": .array(page.blockedShelf), "stacked": .array(page.stackedShelf), "dots": .array(page.shelfDots), "groups": .array(page.groupTitles.map { .string($0) })]
            let search: JSON = ["shown": .bool(page.searchShown), "focused": .bool(page.searching), "query": .string(page.query),
                                "found": .array(page.found.map { .string($0) }), "selected": .number(Double(page.selected)),
                                "selection": page.selection.map { .string($0) } ?? .null, "keyed": .bool(page.keyed), "hints": page.hints,
                                "left": .number(Double(page.searchFrame.minX)), "right": .number(Double(page.searchFrame.maxX))]
            let tasks = controller.deskTasks.map { task -> JSON in ["task": .string(task.id), "title": .string(task.title), "status": task.status.map { .string($0) } ?? .null, "agent": task.agent.map { .string($0) } ?? .null, "stack": task.stack.map { .string($0) } ?? .null, "sub": .string(task.sub)] }
            return ["desk": .bool(controller.desk), "empty": .bool(controller.emptyDesk), "tasks": .array(tasks), "active": controller.active.map { .string($0) } ?? .null,
                    "strip": .bool(!controller.deskStrip.isHidden), "page": .bool(!controller.deskView.isHidden), "title": .string(controller.window.title),
                    "minimized": .bool(controller.window.isMiniaturized),
                    "windowZoomed": .bool(controller.window.isZoomed), "visible": .bool(controller.window.isVisible),
                    "header": controller.agentHeader.isHidden ? .null : .string(controller.agentHeader.text),
                    "shelf": .array(controller.shelf.map { .string($0.id) }), "agents": .array(controller.shelf.map { $0.agent.map { .string($0) } ?? .null }), "running": .number(Double(controller.tally.count)), "tally": .string(controller.deskView.deskTally), "over": .bool(controller.deskView.deskOver),
                    "waiting": .string(controller.deskStrip.waitingText), "stripLayout": controller.deskStrip.geometry, "note": .string(controller.note), "noteShown": .bool(controller.deskView.noteShown), "cheer": .string(controller.cheer),
                    "lead": controller.leadShown.map { .string($0) } ?? .null, "pages": .array(controller.tabBar.pageItems.map { .string($0.title) }),
                    "buildsPage": .bool(!controller.buildsPage.isHidden), "builds": .array(controller.buildsPage.macs.map { mac in ["name": .string(mac.name), "summary": .string(mac.summary), "rows": .array(mac.rows.map { ["job": .string($0.job), "mark": .string($0.mark), "label": .string($0.label), "state": .string($0.state), "note": .string($0.note)] }), "recent": .array(mac.recent.map { ["job": .string($0.job), "label": .string($0.label), "state": .string($0.state)] })] }),
                    "shownPage": controller.shownPage.map { .string($0) } ?? .null,
                    "statsPage": .bool(!controller.statsPage.isHidden), "statsStatus": controller.statsPage.shownStatus.map { .string($0) } ?? .null, "statsLoadings": .number(Double(controller.statsPage.loadings)), "stats": .array(controller.statsPage.shownTiles), "statsSections": .array(controller.statsPage.shownSections),
                    "queuePage": .bool(controller.shownPage == MergeQueuePage.title), "queueCount": controller.tabBar.pageCounts[MergeQueuePage.title].map { .number(Double($0)) } ?? .null,
                    "queue": .array(controller.queuePage.entries.map { ["id": .string($0.id), "task": .string($0.task), "name": .string($0.name), "state": .string($0.state), "said": .string($0.said), "terminal": $0.terminal.map { .string($0) } ?? .null, "needs": $0.needs.map { .string($0) } ?? .null] }),
                    "queueOrigin": controller.queuePage.origin.map { ["title": .string($0.title), "detail": .string($0.detail), "needs": .bool($0.needs), "retry": .bool($0.retry)] } ?? .null,
                    "queueBatch": controller.queuePage.batch.map { ["id": .string($0.id), "title": .string($0.title), "tally": .string($0.tally), "chain": .array($0.chain.map { .string($0) }), "note": $0.note.map { .string($0) } ?? .null, "candidates": .array($0.candidates.map { ["shown": .string($0.shown), "verdict": $0.verdict.map { .string($0) } ?? .null, "landed": .bool($0.landed)] })] } ?? .null,
                    "queuePicked": controller.queuePage.selected.map { .string($0.task) } ?? .null, "queuePanes": controller.queuePanes?.mark ?? .null,
                    "queueTerminal": controller.queuePanes.flatMap { $0.type == "term" && controller.queueEntry.path == nil ? .string($0.entry) : nil } ?? .null,
                    "queueReadOnly": controller.queuePanes.flatMap { self.panes.terminal($0.entry)?.readOnly }.map { .bool($0) } ?? .null,
                    "queueLog": controller.queuePanes.flatMap { $0.type == "term" && controller.queueEntry.path != nil ? self.panes.terminal($0.entry)?.screenText() : nil }.map { .string($0) } ?? .null,
                    "queueEnded": controller.queuePanes?.ended.map { .string($0) } ?? .null,
                    "queueEndedLog": controller.queuePanes?.ended.flatMap { self.panes.terminal($0)?.screenText() }.map { .string($0) } ?? .null,
                    "queueTop": controller.queuePanes.flatMap { $0.type == "term" && controller.queueEntry.path != nil ? self.panes.terminal($0.entry)?.viewportText() : nil }.map { .string($0) } ?? .null,
                    "queueDoc": controller.queuePanes.flatMap { $0.type == "md" ? self.contents.markdown($0.entry)?.text : nil }.map { .string($0) } ?? .null,
                    "queueWaiting": controller.queuePanes.flatMap { $0.type == "note" ? .string(controller.queueNote.text) : nil } ?? .null,
                    "queueShare": controller.queuePanes.map { _ in .number(self.physical.queueShare(id)) } ?? .null,
                    "schedulesPage": .bool(!controller.schedulesPage.isHidden), "scheduleGroups": .array(controller.schedulesPage.groupOrder.map { $0.map { .string($0) } ?? .null }),
                    "schedules": .array(controller.schedulesPage.rows.map { row in
                        ["id": .string(row.id), "name": .string(row.name), "repo": row.repo.map { .string($0) } ?? .null, "rule": .string(row.rule), "target": .string(row.target), "next": .string(row.next), "waiting": .bool(row.waiting), "paused": .bool(row.paused),
                         "open": .bool(controller.schedulesPage.isOpen(row.id)), "runs": .bool(controller.schedulesPage.enabled("\(row.id):run")),
                         "firings": .array(row.firings.map { ["at": .string($0.at), "state": .string($0.state), "shown": .string($0.stateText), "note": .string($0.note)] })]
                    }),
                    "machinesPage": .bool(!controller.machinesPage.isHidden), "cloud": controller.machinesPage.cloudShown.map { ["text": .string($0.text), "page": cloudLinking.map { .string($0.page.absoluteString) } ?? .null, "button": $0.button.map { .string($0) } ?? .null, "second": $0.second.map { .string($0) } ?? .null, "third": $0.third.map { .string($0) } ?? .null, "devices": .array(controller.machinesPage.cloudListed.map { .string($0) }), "notice": controller.machinesPage.cloudNotice.map { .string($0) } ?? .null] } ?? .null, "machines": .array(controller.machinesPage.machines.map { ["name": .string($0.name), "detail": .string($0.detail), "path": .string($0.path), "note": .string($0.note), "tip": .string($0.explanation)] }),
                    "headerTip": controller.agentHeader.toolTip.map { .string($0) } ?? .null, "places": .array(controller.deskTasks.map { $0.place.map { .string($0) } ?? .null }), "window": window(id) ?? .null, "scroll": scrolled, "search": search, "times": page.times, "rows": page.deskRows,
                    "responder": .string(controller.window.firstResponder.map { String(describing: type(of: $0)) } ?? ""),
                    "keyboard": Self.paneHolding(controller.window.firstResponder).map { .string($0) } ?? .null,
                    "highlighted": .array(controller.highlighted.map { .string($0) }), "key": .bool(controller.window.isKeyWindow),
                    "motion": ["deskView": controller.deskView.motion.debug, "strip": controller.deskStrip.motion.debug, "queue": controller.queuePage.motion.debug, "still": .bool(RowAnimator.still)]]
        }
        commands["debug.pairPhone"] = { [weak self] args in
            guard let self else { return [:] }
            if args["cancel"]?.bool == true {
                PhonePairing.shown?.cancelled()
            } else if PhonePairing.shown == nil {
                controllers.values.first?.machinesPage.pair?()
            }
            return ["sheet": .bool(PhonePairing.shown?.attached == true), "code": PhonePairing.shown?.scanned.map { .string($0) } ?? .null]
        }
        commands["debug.web"] = { [weak self] args in
            guard let self, let id = args["pane"]?.string, let web = contents.web(id) else { throw KannaError("wrong_type", "not a web pane") }
            if let script = args["js"]?.string {
                let value = try? await web.webView.evaluateJavaScript(script)
                let data = value.flatMap { try? JSONSerialization.data(withJSONObject: $0, options: [.fragmentsAllowed]) }
                return ["value": .string(data.map { String(decoding: $0, as: UTF8.self) } ?? "null"), "magnification": .number(Double(web.webView.magnification))]
            }
            if let thread = args["act"]?.string { web.markup?.pressAct(thread) }
            if let edit = args["edit"]?.string {
                web.editURL()
                let shown = web.editing ?? ""
                web.submit(edit.replacingOccurrences(of: "{shown}", with: shown))
                return ["editor": .string(shown)]
            }
            let text = try? await web.webView.evaluateJavaScript("document.body ? document.body.innerText : ''") as? String
            var reply: [String: JSON] = ["url": web.webView.url.map { .string(web.unmap($0).absoluteString) } ?? .null, "loaded": web.webView.url.map { .string($0.absoluteString) } ?? .null, "text": .string(text ?? ""), "zoom": .number(Double(web.zoom)), "page_width": .number(Double(web.webView.frame.width)),
                                         "notice": web.shownNotice.map { .string($0) } ?? .null, "markup": .bool(web.markable),
                                         "view": .string(Self.identity(web)), "web_view": .string(Self.identity(web.webView)), "loads": .number(Double(web.loads))]
            guard let markup = web.markup else { return reply }
            let point = { (rect: NSRect) -> JSON in [.number(Double(rect.midX)), .number(Double(markup.bounds.height - rect.midY))] }
            if let selector = args["find"]?.string {
                guard let rect = await markup.rect(of: selector) else { throw KannaError("not_found", "nothing matches \(selector)") }
                return ["at": point(rect), "width": .number(Double(rect.width)), "height": .number(Double(rect.height))]
            }
            reply["cards"] = .object(markup.cards.mapValues { ["at": point($0.rect), "field": point($0.field), "reply": .bool($0.reply), "typing": .bool($0.typing), "waiting": $0.waiting.map { .string($0) } ?? .null] })
            reply["dot_typing"] = .array(markup.typingDots.map { .string($0) })
            reply["threads"] = .array(markup.threads.map { thread in
                var fields: [String: JSON] = ["id": .string(thread.id), "quote": .string(thread.quote), "line": .number(Double(thread.line)), "state": .string(thread.state),
                                              "status": thread.status.map { .string($0) } ?? .null, "error": thread.error.map { .string($0) } ?? .null,
                                              "mark": thread.mark.map { .string($0) } ?? .null,
                                              "messages": .array(thread.messages.map { .string("\($0.who): \($0.text)") })]
                if let page = thread.page {
                    fields["page"] = ["selector": .string(page.selector), "text": .string(page.text), "hash": .string(page.hash),
                                      "box": .array(page.box.map { .number(Double($0)) })]
                }
                return .object(fields)
            })
            reply["marks"] = .object(markup.markRects.mapValues(point))
            reply["areas"] = .object(markup.areaRects.mapValues(point))
            reply["box"] = markup.commentBoxThread.map { .string($0) } ?? .null
            reply["box_text"] = markup.commentBoxText.map { .string($0) } ?? .null
            reply["box_parts"] = Self.boxParts(markup.commentBoxParts)
            reply["box_shown"] = .bool(markup.commentBoxShown)
            reply["active"] = markup.activeThread.map { .string($0) } ?? .null
            reply["agent"] = markup.agent.map { .string($0) } ?? .null
            reply["hash"] = .string(markup.pageHash)
            return reply
        }
        commands["debug.comments"] = { [weak self] args in
            guard let self, let id = args["pane"]?.string else { throw KannaError("bad_request", "debug.comments needs a pane") }
            let markdown = contents.markdown(id), web = contents.web(id)
            guard markdown != nil || web != nil else { throw KannaError("wrong_type", "not a running md or web pane") }
            switch args["press"]?.string {
            case "comments": markdown?.pressComments() ?? web?.pressComments()
            case "threads": markdown?.pressThreads() ?? web?.markup?.pressThreads()
            case "menu": switchComments(id)
            default: break
            }
            if let agent = args["pick"]?.string {
                guard let menu = agentMenu, menu.pane == id, menu.choices.contains(where: { $0.pane == agent }) else { throw KannaError("not_found", "no agent menu offering \(agent)") }
                agentMenu = nil
                request("markup", ["pane": .string(id), "agent": .string(agent)])
            }
            let menu: JSON = agentMenu.flatMap { $0.pane == id ? .array($0.choices.map { ["pane": .string($0.pane), "name": .string($0.name), "detail": .string($0.detail)] }) : nil } ?? .null
            return ["bar": .array((markdown?.barText ?? web?.barText ?? []).map { .string($0) }),
                    "comments_button": .bool(markdown?.commentsButtonShown ?? web?.commentsButtonShown ?? false),
                    "marks": .bool(markdown?.marksShown ?? web?.markup?.marksShown ?? false),
                    "markup": .bool(markdown?.markup ?? web?.markable ?? false), "takes_comments": .bool(takesComments(id)), "menu": menu]
        }
        commands["debug.md"] = { [weak self] args in
            guard let self, let id = args["pane"]?.string, let markdown = contents.markdown(id) else { throw KannaError("wrong_type", "not a running md pane") }
            if let step = args["zoom"]?.number { markdown.zoom(by: Int(step)) }
            if let page = args["page_zoom"]?.number { markdown.set(pageZoom: CGFloat(page)) }
            if let y = args["scroll"]?.number { markdown.scroll(toY: CGFloat(y)) }
            if let step = args["change"]?.number { markdown.jump(by: Int(step)) }
            if let target = args["follow"]?.string { markdown.follow(target) }
            if let thread = args["act"]?.string { markdown.pressAct(thread) }
            if case .array(let pick)? = args["select"], pick.count == 2, let at = pick[0].number, let length = pick[1].number {
                markdown.select(NSRange(location: Int(at), length: Int(length)))
            }
            if let id = args["mark"]?.string {
                guard let rect = markdown.markRect(id) else { throw KannaError("not_found", "no mark for \(id)") }
                return ["x": .number(Double(rect.midX)), "y": .number(Double(markdown.bounds.height - rect.midY))]
            }
            let pressed: JSON = args["tour"]?.string.map { .bool(markdown.pressTour($0)) } ?? .null
            let footer: JSON = markdown.tourFooter.map { ["thread": .string($0.thread), "at": .number(Double($0.at)), "of": .number(Double($0.of)), "back": .bool($0.back), "next": .string($0.next)] } ?? .null
            let threads: [JSON] = markdown.threads.map { thread in
                ["id": .string(thread.id), "quote": .string(thread.quote), "line": .number(Double(thread.line)), "state": .string(thread.state),
                 "status": thread.status.map { .string($0) } ?? .null, "error": thread.error.map { .string($0) } ?? .null,
                 "messages": .array(thread.messages.map { .string("\($0.who): \($0.text)") })]
            }
            let overview = self.overview(markdown.overview, wanted: markdown.overviewWanted, args: args)
            let diagrams: [JSON] = markdown.drawnDiagrams.map { ["type": .string($0.type), "labels": .array($0.labels.map { .string($0) })] }
            let images: [JSON] = markdown.drawnImages.map { .array([.number(Double($0.width)), .number(Double($0.height))]) }
            let lines: JSON = args["lines"]?.bool == true ? .array(markdown.lineStarts.map { .number(Double($0)) }) : .null
            return ["text": .string(markdown.text), "zoom": .number(Double(markdown.zoom)), "text_size": .number(Double(markdown.textSize)),
                    "page_zoom": .number(Double(markdown.pageZoom)), "top_line": markdown.topCharacter.map { .number(Double($0)) } ?? .null,
                    "lines": lines, "scroll_x": .number(Double(markdown.scrollLeft)), "diagrams": .array(diagrams), "images": .array(images),
                    "render_ms": .number(markdown.renderMs), "parse_ms": .number(markdown.parseMs), "scroll": .number(Double(markdown.scrollTop)),
                    "top": markdown.top.map { ["text": .string($0.text), "fraction": .number(Double($0.fraction))] } ?? .null,
                    "layout_width": .number(Double(markdown.layoutWidth)), "threads": .array(threads),
                    "box": markdown.commentBoxThread.map { .string($0) } ?? .null, "box_text": markdown.commentBoxText.map { .string($0) } ?? .null,
                    "active": markdown.activeThread.map { .string($0) } ?? .null, "agent": markdown.agent.map { .string($0) } ?? .null,
                    "markup": .bool(markdown.markup), "path": .string(markdown.path), "name": .string(markdown.docName), "view": .string(Self.identity(markdown)), "loads": .number(Double(markdown.loads)), "diff": markdown.diffBase.map { .string($0) } ?? .null,
                    "changes": markdown.diffBase == nil ? .null : .number(Double(markdown.changes.count)), "diff_error": markdown.diffError.map { .string($0) } ?? .null,
                    "box_parts": Self.boxParts(markdown.commentBoxParts), "box_shown": .bool(markdown.commentBoxShown),
                    "cards": .object(markdown.cards.mapValues { ["typing": .bool($0.typing), "waiting": $0.waiting.map { .string($0) } ?? .null, "reply": .bool($0.reply)] }),
                    "tour": footer, "pressed": pressed, "overview": overview, "pictures": .number(Double(markdown.pictures)),
                    "threads_shown": .bool(markdown.threadsShown), "width": .number(Double(markdown.bounds.width))]
        }
        commands["debug.code"] = { [weak self] args in
            guard let self, let id = args["pane"]?.string, let code = contents.code(id) else { throw KannaError("wrong_type", "not a running code pane") }
            if let line = args["reveal"]?.number { code.reveal(line: Int(line)) }
            if let line = args["pick"]?.number { code.reveal(line: Int(line), toTop: true) }
            if let offset = args["offset_x"]?.number { code.scrollAcross(to: CGFloat(offset)) }
            if case .array(let pick)? = args["select"], pick.count == 3, let line = pick[0].number, let column = pick[1].number, let length = pick[2].number {
                code.select(line: Int(line), column: Int(column), length: Int(length))
            }
            let overview = self.overview(code.overview, wanted: code.overviewWanted, args: args)
            var out: [String: JSON] = code.debugNumbers.mapValues { .number($0) }
            out["overview"] = overview
            out["text"] = .string(code.file.text)
            out["path"] = .string(code.path)
            out["language"] = code.language.map { .string($0) } ?? .null
            out["comment_text"] = code.commentText.map { .string($0) } ?? .null
            if let to = args["tour"]?.string { out["pressed"] = .bool(code.pressTour(to)) }
            out["tour"] = code.tourFooter.map { ["at": .number(Double($0.at)), "of": .number(Double($0.of)), "back": .bool($0.back), "next": .string($0.next), "visible": .bool($0.visible)] } ?? .null
            out["pinned_rows"] = .array(code.pinnedMarks.map { line, marks in
                let ranges: ([NSRange]) -> JSON = { .array($0.map { .array([.number(Double($0.location)), .number(Double($0.length))]) }) }
                return ["line": .number(Double(line)), "selection": ranges(marks.selection), "matches": ranges(marks.matches), "current": .bool(marks.current),
                        "comment": .bool(marks.commented), "dimmed": .bool(marks.dimmed), "changed": .bool(marks.changed), "flashing": .bool(marks.flashing)]
            })
            out["captures"] = .array(code.highlights.spans.prefix(200).map { .array([.number(Double($0.range.location)), .number(Double($0.range.length)), .string($0.capture)]) })
            return out
        }
        commands["debug.run"] = { [weak self] args in
            guard let self, let id = args["pane"]?.string, let run = contents.run(id) else { throw KannaError("wrong_type", "not a running run pane") }
            if let action = args["press"]?.string { run.press(action, note: args["note"]?.string) }
            if let n = args["diff"]?.number { run.toggleDiff(Int(n)) }
            if let spot = args["reveal"]?.string { run.reveal(spot) }
            guard let notice = run.notice else { return ["failure": run.failure.map { .string($0) } ?? .null] }
            let graph = run.graph
            return ["run": .string(notice.run), "state": .string(notice.state), "badge": .string(notice.badge), "subtitle": .string(run.subtitle),
                    "enabled": .object(run.enabled.mapValues { .bool($0) }), "card": notice.card.map { .string($0.title) } ?? .null, "cardShown": .bool(run.cardShown),
                    "tiles": .array(run.tiles.map { .array([.string($0.value), .string($0.label)]) }), "rows": .array(run.rows.map { .array($0.map { .string($0) }) }),
                    "workers": .array(run.workerLines.map { .string($0) }), "legend": .array(run.legend.map { .string($0) }), "flash": run.flashed.map { .string($0) } ?? .null, "said": run.said.map { .string($0) } ?? .null,
                    "revisions": .array(run.revisionLines.map { .string($0) }), "diff": .array(run.diffLines.map { .string($0) }),
                    "nodes": .array(graph.nodes.map { .object(["id": .string($0.node.id), "state": $0.node.state.map { .string($0) } ?? .null, "visits": .number(Double($0.node.visits)),
                                                              "frame": .array([$0.frame.minX, $0.frame.minY, $0.frame.width, $0.frame.height].map { .number(Double($0)) })]) }),
                    "edges": .array(graph.edges.map { .object(["from": .string($0.edge.from), "to": .string($0.edge.to), "route": .string($0.edge.route), "taken": .bool($0.edge.taken)]) })]
        }
        commands["debug.serial"] = { [weak self] args in
            guard let self, let id = args["pane"]?.string, let serial = contents.serial(id) else { throw KannaError("wrong_type", "not a running serial pane") }
            if let text = args["type"]?.string { serial.type(text, ending: args["ending"]?.bool ?? true) }
            if let hex = args["hex"]?.bool { serial.set(hex: hex) }
            if args["time"]?.bool != nil, args["time"]?.bool != serial.showTime { serial.toggleTime() }
            if args["pause"]?.bool == true, !serial.paused { serial.togglePause() }
            if args["follow"]?.bool == true { serial.follow() }
            if args["clear"]?.bool == true { serial.clear() }
            return ["text": .string(serial.text), "rows": .number(Double(serial.rows.count)), "state": .string(serial.state.state), "path": .string(serial.state.path),
                    "baud": .number(Double(serial.state.baud)), "send": .bool(serial.sendEnabled), "status": .string(serial.statusText), "hex": .bool(serial.hex),
                    "time": .bool(serial.showTime), "paused": .bool(serial.paused), "following": .bool(serial.following), "unseen": .number(Double(serial.unseen)),
                    "history": .array(serial.history.map { .string($0) }), "failure": serial.failure.map { .string($0) } ?? .null]
        }
        commands["debug.diff"] = { [weak self] args in
            guard let self, let id = args["pane"]?.string, let diff = contents.diff(id) else { throw KannaError("wrong_type", "not a running diff pane") }
            if let keys = args["keys"]?.string { for key in keys { _ = diff.press(key == "~" ? "\r" : String(key)) } }
            if let view = args["view"]?.string { diff.setView(view) }
            if let step = args["zoom"]?.number { diff.zoom(by: Int(step)) }
            if let path = args["fold"]?.string { diff.toggle(file: path, all: false) }
            if let path = args["show"]?.string { diff.showFolded(path) }
            if let path = args["pick"]?.string { diff.pick(path) }
            if args["refresh"]?.bool == true { diff.refresh() }
            let overview = self.overview(diff.overview, wanted: diff.overviewWanted, args: args)
            let rows: [JSON] = diff.debugRows.map { row in
                .object(row.mapValues { value in
                    if let text = value as? String { return .string(text) }
                    if let number = value as? Int { return .number(Double(number)) }
                    return .null
                })
            }
            let files: [JSON] = (diff.result?.files ?? []).map { file in
                ["path": .string(file.path), "status": .string(file.status), "added": .number(Double(file.added)), "removed": .number(Double(file.removed)),
                 "fold": file.fold.map { .string($0) } ?? .null, "untracked": .bool(file.untracked == true), "size": file.size.map { .number(Double($0)) } ?? .null]
            }
            return ["command": .string(diff.result?.command ?? ""), "error": diff.result?.error.map { .string($0) } ?? .null, "files": .array(files), "rows": .array(rows),
                    "current": diff.current.map { .number(Double($0)) } ?? .null, "view": .string(diff.view.rawValue), "updating": .bool(diff.updating),
                    "serial": .number(Double(diff.serial)), "stale": .bool(diff.stale), "latest": diff.pending.map { .number(Double($0.serial)) } ?? .null, "notice": diff.notice.map { .string($0) } ?? .null,
                    "bound": diff.boundMessage.map { .string($0) } ?? .null, "receipts": .number(Double(diff.receipts)), "rowCount": .number(Double(diff.document.rows.count)),
                    "fresh": .array(diff.fresh.sorted().map { .number(Double($0)) }), "zoom": .number(Double(diff.zoom)),
                    "highlighted": .number(Double(diff.highlightedFiles)), "list": .bool(diff.listShown), "width": .number(diff.bounds.width),
                    "selected": diff.selectedFile.map { .string($0) } ?? .null, "sticky": diff.stickyFile.map { .string($0) } ?? .null,
                    "columns": .array(diff.debugColumns.map { .object($0.mapValues { .number($0) }) }), "overview": overview,
                    "colors": .array((args["colors"]?.number).map { diff.colors(atRow: Int($0)).map { .string($0) } } ?? [])]
        }
        commands["debug.log"] = { [weak self] args in
            guard let self, let id = args["pane"]?.string, let log = contents.log(id) else { throw KannaError("wrong_type", "not a running log pane") }
            if let hash = args["select"]?.string { log.reveal(hash); log.select(hash) }
            if let keys = args["keys"]?.string { for key in keys { _ = log.press(key == "~" ? "\r" : String(key)) } }
            if let step = args["zoom"]?.number { log.zoom(by: Int(step)) }
            if let hash = args["fold"]?.string { log.toggle(hash) }
            if let query = args["find"]?.string { query.isEmpty ? log.closeFind() : log.find(query) }
            if args["next"]?.bool == true { log.findStep(forward: true) }
            if args["refresh"]?.bool == true { log.refresh() }
            if args["copy"]?.bool == true { log.copyHash() }
            if args["diff"]?.bool == true { log.openDiff() }
            log.layoutSubtreeIfNeeded()
            return ["command": .string(log.result?.command ?? ""), "range": .array((log.result?.range ?? []).map { .string($0) }), "main": .string(log.result?.main ?? ""),
                    "error": log.result?.error.map { .string($0) } ?? .null, "rows": .array(log.debugRows.map(JSON.from)), "lanes": .number(Double(log.graph.lanes)),
                    "total": .number(Double(log.result?.rows.count ?? 0)), "selected": log.selected.map { .string($0) } ?? .null,
                    "serial": .number(Double(log.serial)), "stale": .bool(log.stale), "latest": log.pending.map { .number(Double($0.serial)) } ?? .null,
                    "held": log.heldText.map { .string($0) } ?? .null, "notice": log.notice.map { .string($0) } ?? .null,
                    "fresh": .array(log.fresh.sorted().map { .string($0) }), "open": .array(log.open.sorted().map { .string($0) }),
                    "find": log.finding ? .string(log.query) : .null, "hits": .array(log.hits.map { .string($0) }),
                    "detail": log.detail.map { .string($0.hash) } ?? .null, "detailShown": .bool(log.detailShown), "zoom": .number(Double(log.zoom)), "width": .number(log.bounds.width)]
        }
        commands["debug.ios"] = { [weak self] args in
            guard let self, let id = args["pane"]?.string else { throw KannaError("wrong_type", "not a running ios pane") }
            if let answer = args["approve"]?.bool, let view = contents.ios(id) { return ["answered": .bool(view.answer(answer))] }
            guard let screen = contents.ios(id)?.screen else { throw KannaError("wrong_type", "not a running ios pane") }
            if let x = args["x"]?.number, let y = args["y"]?.number {
                screen.touch(.leftMouseDown, at: CGPoint(x: x, y: y))
                try await Task.sleep(for: .milliseconds(80))
                screen.touch(.leftMouseUp, at: CGPoint(x: x, y: y))
            }
            if args["home"]?.bool == true { screen.pressHome() }
            return ["width": .number(screen.pixelSize.width), "height": .number(screen.pixelSize.height)]
        }
    }

    private static func paneHolding(_ responder: NSResponder?) -> String? {
        var view = responder as? NSView
        while let current = view {
            if let pane = current as? PaneView { return pane.id }
            view = current.superview
        }
        return nil
    }

    private func overview(_ view: OverviewView, wanted: @autoclosure () -> Bool, args: JSON) -> JSON {
        if let on = args["overview_enabled"]?.bool { setOverview(on) }
        if let hover = args["overview_hover"]?.bool { view.hover(hover) }
        if let y = args["overview_click"]?.number {
            view.press(at: NSPoint(x: 20, y: y))
            view.release()
        }
        if let y = args["overview_marks_click"]?.number {
            view.press(at: NSPoint(x: OverviewMetrics.width - 4, y: y))
            view.release()
        }
        if case .array(let drag)? = args["overview_drag"], drag.count == 2, let from = drag[0].number, let to = drag[1].number {
            view.press(at: NSPoint(x: 20, y: from))
            view.move(to: NSPoint(x: 20, y: to))
            if args["overview_hold"]?.bool != true { view.release() }
        }
        view.superview?.layoutSubtreeIfNeeded()
        var out: [String: JSON] = view.debugState.mapValues { .number($0) }
        out["shown"] = .bool(!view.isHidden)
        out["wanted"] = .bool(wanted())
        out["enabled"] = .bool(OverviewSetting.enabled)
        out["marks_by_kind"] = .object(view.debugMarks.mapValues { .number(Double($0)) })
        return .object(out)
    }

    private static func identity(_ object: AnyObject) -> String { String(UInt(bitPattern: ObjectIdentifier(object).hashValue), radix: 16) }

    private static func boxParts(_ parts: [String: NSRect]?) -> JSON {
        guard let parts else { return .null }
        return .object(parts.mapValues { .array([$0.minX, $0.minY, $0.width, $0.height].map { .number(Double($0)) }) })
    }

    private func terminal(_ reference: String?) throws -> TerminalSurfaceView {
        let shown = keyWindow.map { WindowController.shownPanes($0) } ?? []
        let id = try reference.map(resolve) ?? focusedPane.flatMap { panes.terminal($0) != nil ? $0 : nil } ?? shown.first { panes.terminal($0) != nil }
        guard let id, let view = panes[id] else { throw KannaError("not_found", "no pane \"\(reference ?? "")\" on screen") }
        guard let terminal = view.terminal else { throw KannaError("wrong_type", "\(id) is not a terminal") }
        guard terminal.surface != nil else { throw KannaError("not_found", "\(id)'s terminal is not running") }
        return terminal
    }

    private func pressKey(_ args: JSON) throws -> [String: JSON] {
        guard let name = args["key"]?.string else { throw KannaError("bad_request", "debug.key needs a key") }
        used()
        var window = keyWindow?["id"]?.string.flatMap { controllers[$0]?.window }
        if let reference = args["pane"]?.string {
            let view = try terminal(reference)
            window = view.window
            if window?.firstResponder !== view { window?.makeFirstResponder(view) }
        }
        guard let window else { throw KannaError("not_found", "no window") }
        guard let event = SyntheticKey.event(name, window: window) else { throw KannaError("bad_request", "unknown key \"\(name)\"") }
        if args["real"]?.bool == true {
            NSApp.sendEvent(SyntheticKey.native(name) ?? event)
            if let up = NSEvent.keyEvent(with: .keyUp, location: .zero, modifierFlags: event.modifierFlags, timestamp: event.timestamp, windowNumber: event.windowNumber, context: nil, characters: event.characters ?? "", charactersIgnoringModifiers: event.charactersIgnoringModifiers ?? "", isARepeat: false, keyCode: event.keyCode) { NSApp.sendEvent(up) }
            return ["real": true]
        }
        if !event.modifierFlags.intersection([.command, .control, .option]).isEmpty, window.performKeyEquivalent(with: event)
            || Self.performResponderItem(event, in: window) || NSApp.mainMenu?.performKeyEquivalent(with: event) == true {
            return ["characters": .string(event.characters ?? ""), "charactersIgnoringModifiers": .string(event.charactersIgnoringModifiers ?? ""), "menu": true]
        }
        window.sendEvent(event)
        return ["characters": .string(event.characters ?? ""), "charactersIgnoringModifiers": .string(event.charactersIgnoringModifiers ?? "")]
    }

    private static var keyViewPicker: CFRunLoopObserver?
    private static var keyViewsPicked = Set<String>()

    private func pickKeyViewsAsActive() {
        guard Self.keyViewPicker == nil else { return }
        Self.keyViewsPicked = Set(controllers.keys)
        let observer = CFRunLoopObserverCreateWithHandler(nil, CFRunLoopActivity.beforeTimers.rawValue | CFRunLoopActivity.beforeWaiting.rawValue, true, 0) { [weak self] _, _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                for (id, controller) in self.controllers where Self.keyViewsPicked.insert(id).inserted && controller.window.firstResponder === controller.window {
                    controller.window.recalculateKeyViewLoop()
                    controller.window.selectNextKeyView(nil)
                }
            }
        }
        CFRunLoopAddObserver(CFRunLoopGetMain(), observer, .commonModes)
        Self.keyViewPicker = observer
    }

    private static func performResponderItem(_ event: NSEvent, in window: NSWindow) -> Bool {
        func find(_ menu: NSMenu?) -> NSMenuItem? {
            for item in menu?.items ?? [] {
                if let found = find(item.submenu) { return found }
                let modifiers = event.modifierFlags.intersection([.command, .control, .option, .shift])
                if item.target == nil, item.action != nil, !item.keyEquivalent.isEmpty, item.keyEquivalent == event.charactersIgnoringModifiers,
                   item.keyEquivalentModifierMask.intersection([.command, .control, .option, .shift]) == modifiers { return item }
            }
            return nil
        }
        guard let item = find(NSApp.mainMenu), let action = item.action, let responder = window.firstResponder else { return false }
        return responder.tryToPerform(action, with: item)
    }

    private func click(_ args: JSON) throws -> [String: JSON] {
        let window: NSWindow, point: NSPoint
        var drop: NSPoint?
        if let reference = args["pane"]?.string {
            let id = try resolve(reference)
            guard let view = panes[id], let paneWindow = view.window else { throw KannaError("not_found", "pane \"\(id)\" is not on screen") }
            var at = [view.bounds.midX, view.bounds.midY]
            if case .array(let list)? = args["at"] { at = list.compactMap(\.number).map { CGFloat($0) } }
            guard at.count == 2 else { throw KannaError("bad_request", "at is [x, y]") }
            window = paneWindow
            point = view.convert(NSPoint(x: at[0], y: view.bounds.height - at[1]), to: nil)
        } else if let task = args["task"]?.string {
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id] else { throw KannaError("not_found", "no window \"\(id)\"") }
            let spots = !controller.deskView.isHidden ? controller.deskView.rows : controller.deskStrip.items
            guard let spot = spots.first(where: { $0.task == task }) else { throw KannaError("not_found", "\(task) is not on \(id)'s Desk") }
            window = controller.window
            point = spot.center
            if let target = args["drop"]?.string {
                guard !controller.deskView.isHidden else { throw KannaError("bad_request", "drop needs \(id)'s Desk view showing") }
                switch target {
                case "shelf": drop = controller.deskView.shelfDrop
                case "desk": drop = controller.deskView.deskDrop
                default: throw KannaError("bad_request", "drop is shelf or desk")
                }
            }
        } else if let task = args["shelf"]?.string {
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id], let spot = controller.deskView.shelfRows.first(where: { $0.task == task }) else { throw KannaError("not_found", "\(task) isn't on \(id)'s Shelf") }
            guard controller.deskView.visibleShelf.contains(task) else { throw KannaError("not_found", "\(task) is scrolled out of \(id)'s view") }
            window = controller.window
            point = spot.center
        } else if let title = args["statsChip"]?.string {
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id], let chip = controller.statsPage.chips[title] else { throw KannaError("not_found", "no chip \(title) in \(id)'s Stats") }
            controller.statsPage.scrollToPipelines()
            controller.statsPage.displayIfNeeded()
            window = controller.window
            point = chip.convert(NSPoint(x: chip.bounds.midX, y: chip.bounds.midY), to: nil)
        } else if let tile = args["stats"]?.string {
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id], let list = controller.statsPage.lists[tile], let spot = list.center(of: Int(args["row"]?.number ?? 0)) else { throw KannaError("not_found", "no row \(Int(args["row"]?.number ?? 0)) in \(id)'s Stats list \(tile)") }
            window = controller.window
            point = spot
        } else if let control = args["schedule"]?.string {
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id], let spot = controller.schedulesPage.center(of: control) else { throw KannaError("not_found", "no \(control) on \(id)'s Schedules page") }
            window = controller.window
            point = spot
        } else if args["queueRetry"]?.bool == true {
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id], let spot = controller.queuePage.retryCenter else { throw KannaError("not_found", "nothing to try again on \(id)'s Merge queue tab") }
            window = controller.window
            point = spot
        } else if let entry = args["queue"]?.string {
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id], let spot = controller.queuePage.center(of: entry, takeOut: args["takeOut"]?.bool == true, resume: args["resume"]?.bool == true) else { throw KannaError("not_found", "no \(entry) on \(id)'s Merge queue tab") }
            window = controller.window
            point = spot
        } else if let task = args["shelfLog"]?.string {
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id], let spot = controller.deskView.shelfLogs.first(where: { $0.task == task }) else { throw KannaError("not_found", "\(task) has no Log on \(id)'s Shelf") }
            window = controller.window
            point = spot.center
        } else if let control = args["cloud"]?.string {
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id], let spot = controller.machinesPage.center(ofCloud: control) else { throw KannaError("not_found", "no Kanna Cloud \(control) on \(id)'s Machines page") }
            window = controller.window
            point = spot
        } else if let page = args["page"]?.string {
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id], let spot = controller.tabBar.pageItems.first(where: { $0.title == page }) else { throw KannaError("not_found", "no \(page) tab on \(id)") }
            window = controller.window
            point = spot.center
        } else if let id = args["deskNote"]?.string {
            guard let controller = controllers[id], let spot = controller.deskView.noteClose else { throw KannaError("not_found", "\(id)'s Desk view shows no note") }
            window = controller.window
            point = spot
        } else if let id = args["deskView"]?.string {
            guard let controller = controllers[id], !controller.agentHeader.isHidden else { throw KannaError("not_found", "\(id) shows no agent header") }
            window = controller.window
            point = controller.agentHeader.deskViewCenter
        } else if let id = args["newTab"]?.string {
            guard let controller = controllers[id], !controller.agentHeader.isHidden, controller.tabless else { throw KannaError("not_found", "\(id) shows no New Tab in its agent header") }
            window = controller.window
            point = controller.agentHeader.plusCenter
        } else {
            let id = args["tab"]?.string ?? ""
            guard let state = windowOf(tab: id), let controller = state["id"]?.string.flatMap({ controllers[$0] }),
                  let center = { controller.tabBar.reveal(id); return controller.tabBar.center(of: id) }() else { throw KannaError("not_found", "no tab \"\(id)\" on screen") }
            window = controller.window
            point = center
        }
        if let button = args["button"]?.number {
            let type: NSEvent.EventType = button == 1 ? .rightMouseDown : .otherMouseDown
            guard let cg = NSEvent.mouseEvent(with: type, location: point, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                                              windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1)?.cgEvent
            else { throw KannaError("bad_request", "can't make that mouse event") }
            cg.setIntegerValueField(.mouseEventButtonNumber, value: Int64(button))
            guard let down = NSEvent(cgEvent: cg) else { throw KannaError("bad_request", "can't make that mouse event") }
            if button == 1 {
                var view = window.contentView?.hitTest(window.contentView?.convert(point, from: nil) ?? point)
                var menu: NSMenu?
                while let current = view, menu == nil {
                    if let terminal = current as? TerminalSurfaceView {
                        menu = terminal.paneMenu ?? NSMenu()
                    } else {
                        menu = current.menu(for: down)
                    }
                    view = current.superview
                }
                let items = (menu?.items ?? []).filter { !$0.isSeparatorItem }.map { JSON.string($0.title) }
                return ["menu": .array(items)]
            }
            window.sendEvent(down)
            return [:]
        }
        PageMarkupView.scriptedCommand = args["command"]?.bool == true
        var drag = drop
        if case .array(let list)? = args["to"], let reference = args["pane"]?.string, let view = panes[try resolve(reference)] {
            let to = list.compactMap(\.number).map { CGFloat($0) }
            guard to.count == 2 else { throw KannaError("bad_request", "to is [x, y]") }
            drag = view.convert(NSPoint(x: to[0], y: view.bounds.height - to[1]), to: nil)
        }
        for count in 1...max(1, Int(args["clicks"]?.number ?? 1)) {
            func event(_ type: NSEvent.EventType, at location: NSPoint? = nil) -> NSEvent? {
                NSEvent.mouseEvent(with: type, location: location ?? point, modifierFlags: args["command"]?.bool == true ? [.command] : [],
                                   timestamp: ProcessInfo.processInfo.systemUptime,
                                   windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: count, pressure: 1)
            }
            guard let down = event(.leftMouseDown), let up = event(.leftMouseUp, at: drag) else { continue }
            if let drag {
                for step in 1...4 {
                    let t = CGFloat(step) / 4
                    if let moved = event(.leftMouseDragged, at: NSPoint(x: point.x + (drag.x - point.x) * t, y: point.y + (drag.y - point.y) * t)) {
                        NSApp.postEvent(moved, atStart: false)
                    }
                }
            }
            NSApp.postEvent(up, atStart: false)
            if window.isKeyWindow {
                NSApp.sendEvent(down)
            } else if let content = window.contentView, let view = content.hitTest(content.convert(point, from: nil)) {
                if view.acceptsFirstResponder { window.makeFirstResponder(view) }
                view.mouseDown(with: down)
            }
        }
        return [:]
    }

    private func wheel(_ args: JSON) async throws -> [String: JSON] {
        if let tile = args["statsTable"]?.string {
            let id = args["window"]?.string ?? keyWindow?["id"]?.string ?? ""
            guard let controller = controllers[id], let point = controller.statsPage.tableSpot(tile) else { throw KannaError("not_found", "no table \(tile) in \(id)'s Stats") }
            let before = controller.statsPage.top
            try await sendWheel(args, at: point, in: controller.window)
            return ["before": .number(Double(before)), "scroll": .number(Double(controller.statsPage.top)), "side": .number(Double(controller.statsPage.tableLeft(tile) ?? 0))]
        }
        let id = try resolve(args["pane"]?.string ?? focusedPane ?? "")
        guard let view = panes.keyView(id), let window = view.window else { throw KannaError("wrong_type", "pane is not on screen") }
        let area = view.visibleRect.intersection(view.bounds)
        try await sendWheel(args, at: view.convert(NSPoint(x: area.midX, y: area.midY), to: nil), in: window)
        return ["scroll": .number(Double(contents.markdown(id)?.scrollTop ?? 0))]
    }

    private func sendWheel(_ args: JSON, at point: NSPoint, in window: NSWindow) async throws {
        let height = NSScreen.screens.first?.frame.height ?? 0
        let across = Int32(args["delta_x"]?.number ?? 0)
        let delta = Int32(args["delta"]?.number ?? (across == 0 ? -40 : 0))
        let count = Int(args["count"]?.number ?? 10)
        let pause = Int(args["every_ms"]?.number ?? 16)
        for index in 0..<count {
            guard let cg = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 2, wheel1: delta, wheel2: across, wheel3: 0) else { continue }
            cg.location = CGPoint(x: point.x, y: height - point.y)
            cg.setIntegerValueField(.scrollWheelEventScrollPhase, value: index == 0 ? 1 : index == count - 1 ? 4 : 2)
            guard let event = NSEvent(cgEvent: cg) else { continue }
            window.sendEvent(event)
            try await Task.sleep(for: .milliseconds(pause))
        }
    }

    private func pinch(_ args: JSON) async throws -> [String: JSON] {
        let id = try resolve(args["pane"]?.string ?? focusedPane ?? "")
        guard let view = panes.keyView(id), let window = view.window else { throw KannaError("wrong_type", "pane is not on screen") }
        if args["outline"]?.bool == true { panes[id]?.focused = true }
        var steps = [0.1, 0.1, 0.1, 0.1, 0.1]
        if case .array(let list)? = args["steps"] { steps = list.compactMap(\.number) }
        let area = view.visibleRect.intersection(view.bounds)
        var point = view.convert(NSPoint(x: area.midX, y: area.midY), to: nil)
        if case .array(let list)? = args["at"] {
            let at = list.compactMap(\.number).map { CGFloat($0) }
            guard at.count == 2 else { throw KannaError("bad_request", "at is [x, y]") }
            point = view.convert(NSPoint(x: at[0], y: view.isFlipped ? at[1] : view.bounds.height - at[1]), to: nil)
        }
        var drift = NSPoint.zero
        if case .array(let list)? = args["drift"] {
            let by = list.compactMap(\.number).map { CGFloat($0) }
            guard by.count == 2 else { throw KannaError("bad_request", "drift is [x, y]") }
            drift = NSPoint(x: by[0], y: -by[1])
        }
        let height = NSScreen.screens.first?.frame.height ?? 0
        let gesture = CGEventType(rawValue: 29)!
        let gestureKind = CGEventField(rawValue: 110)!
        let magnification = CGEventField(rawValue: 113)!
        let phaseField = CGEventField(rawValue: 132)!
        let zoomGesture: Int64 = 8
        var zooms: [JSON] = [], renders: [JSON] = [], tops: [JSON] = [], widths: [JSON] = [], spots: [JSON] = []
        let phases = [(1, 0.0)] + steps.map { (2, $0) } + [(4, 0.0)]
        for (phase, value) in phases {
            guard let cg = CGEvent(source: nil) else { continue }
            cg.type = gesture
            cg.location = CGPoint(x: point.x, y: height - point.y)
            cg.setIntegerValueField(gestureKind, value: zoomGesture)
            cg.setDoubleValueField(magnification, value: value)
            cg.setIntegerValueField(phaseField, value: Int64(phase))
            guard let event = NSEvent(cgEvent: cg) else { continue }
            window.sendEvent(event)
            point = NSPoint(x: point.x + drift.x, y: point.y + drift.y)
            try await Task.sleep(for: .milliseconds(40))
            if phase == 2, let markdown = contents.markdown(id) {
                zooms.append(.number(Double(markdown.zoom)))
                renders.append(.number(markdown.renderMs))
                tops.append(markdown.topCharacter.map { .number(Double($0)) } ?? .null)
                widths.append(.number(Double(markdown.layoutWidth)))
            } else if phase == 2, let web = contents.web(id) {
                zooms.append(.number(Double(web.zoom)))
                if let spot = try? await web.webView.evaluateJavaScript("[visualViewport.pageLeft, visualViewport.pageTop, visualViewport.scale]") as? [Double] {
                    spots.append(.array(spot.map { .number($0) }))
                }
            }
        }
        return ["zooms": .array(zooms), "render_ms": .array(renders), "top_lines": .array(tops), "layout_widths": .array(widths), "spots": .array(spots)]
    }
}

private func memoryFootprint() -> UInt64 {
    var info = task_vm_info_data_t()
    var count = mach_msg_type_number_t(MemoryLayout<task_vm_info_data_t>.size / MemoryLayout<natural_t>.size)
    let result = withUnsafeMutablePointer(to: &info) {
        $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) { task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count) }
    }
    return result == KERN_SUCCESS ? info.phys_footprint : 0
}
