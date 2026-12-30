import SwiftUI

func placeInLine(_ n: Int) -> String {
    let suffix = switch (n % 10, n % 100) {
    case (_, 11...13): "th"
    case (1, _): "st"
    case (2, _): "nd"
    case (3, _): "rd"
    default: "th"
    }
    return "\(n)\(suffix) in line"
}

extension WorkItem {
    var queuePlace: String {
        guard let q = queue else { return "" }
        let place = q.position.map(placeInLine) ?? ""
        guard q.stage == "queued", let after = q.after else { return place }
        return "\(place), after \(after)"
    }

    var awayMachine: String { machine ?? "its machine" }

    func line(naming: Bool) -> AttributedString {
        var parts: [String] = []
        switch status {
        case .merging: parts = [queue?.stage ?? "queued", queue?.why ?? queuePlace]
        case .failed: parts = ["merge failed", failed ?? ""]
        case .ready: parts = ["ready"]
        case .conflicts: parts = ["conflicts"]
        case .stale: parts = ["stale", "behind \(after)"]
        case .idle where !after.isEmpty, .stopped where !after.isEmpty: parts = [status.words.lowercased(), "merges after \(after)"]
        case .blocked: parts = ["blocked by \(after)"]
        case .waiting: parts = ["not started"]
        default: parts = [status.words.lowercased(), age]
        }
        if away {
            parts += starts ? ["starts when \(awayMachine) is back"] : ["as last known", "\(awayMachine) is away"]
        } else {
            if let why { parts = ["didn't start", why] }
            if naming { parts.append(machine ?? "") }
        }
        var out = AttributedString(parts.filter { !$0.isEmpty }.joined(separator: " · "))
        if status == .needs || status == .merging, let r = out.range(of: "needs you") {
            out[r].foregroundColor = K.warn
            out[r].font = .system(size: 13, weight: .medium)
        }
        if status == .failed, let r = out.range(of: "merge failed") {
            out[r].foregroundColor = K.bad
            out[r].font = .system(size: 13, weight: .medium)
        }
        return out
    }
}

struct ShelfView: View {
    @Environment(Store.self) private var store
    @State private var query = ""

    private func filtered(_ list: [WorkItem]) -> [WorkItem] {
        guard !query.isEmpty else { return list }
        return list.filter { $0.name.lowercased().contains(query.lowercased()) }
    }

    var body: some View {
        VStack(spacing: 0) {
            OfflineBanner(detail: "This is the Shelf as it was at \(store.asOf).", connectingDetail: "This is the Shelf as it was at \(store.asOf). Pick waits until it's connected.")
            ScrollView {
                VStack(spacing: 0) {
                    HStack(spacing: 6) {
                        Image(systemName: "magnifyingglass").font(.system(size: 14))
                        TextField("Find a task", text: $query).foregroundStyle(K.text)
                    }
                    .foregroundStyle(K.muted)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 7)
                    .background(K.panel, in: RoundedRectangle(cornerRadius: 10))
                    .padding(.horizontal, 16)
                    .padding(.top, 10)
                    .padding(.bottom, 2)
                    Group {
                        let desk = store.onDesk
                        if !filtered(desk).isEmpty {
                            GroupHead(title: "Desk", count: "\(desk.count) of \(store.repo.deskLimit)")
                            ForEach(filtered(desk)) { TaskRow(item: $0) }
                        }
                        let merging = store.repo.tasks.filter { !$0.desk && $0.status == .merging }.sorted { ($0.queue?.position ?? .max) < ($1.queue?.position ?? .max) }
                        if !filtered(merging).isEmpty {
                            GroupHead(title: "Merging", count: "\(merging.count)")
                            ForEach(filtered(merging)) { TaskRow(item: $0) }
                        }
                        let shelf = store.repo.tasks.filter { !$0.desk && $0.status != .merging }
                        GroupHead(title: "Shelf", count: "\(shelf.count)")
                        ForEach(filtered(shelf)) { TaskRow(item: $0) }
                        if query.isEmpty {
                            NavigationLink { DoneList() } label: {
                                Row(title: "", sub: nil, divider: false) { Text("\(store.repo.done.count) done lately").foregroundStyle(K.muted) } trail: { ChevronRight() }
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .opacity(store.offline || store.slow ? 0.55 : 1)
                }
            }
        }
        .background(K.bg)
        .scrollDismissesKeyboard(.interactively)
        .refreshable { store.refreshShelf() }
        .offlineSub(store)
    }
}

struct TaskRow: View {
    var item: WorkItem
    @Environment(Store.self) private var store

    var body: some View {
        NavigationLink(value: item.id) {
            Row(title: item.name, sub: item.line(naming: store.repo.machines > 1)) { Dot(status: item.status) } trail: { ChevronRight() }
        }
        .buttonStyle(.plain)
    }
}

struct DoneList: View {
    @Environment(Store.self) private var store

    var body: some View {
        ScrollView {
            VStack(spacing: 0) {
                ForEach(store.repo.done, id: \.self) { name in
                    Row(title: name, sub: store.repo.landed.contains(name) ? "landed" : "done") {
                        Image(systemName: "checkmark").font(.system(size: 11, weight: .bold)).foregroundStyle(K.ok).frame(width: 10)
                    } trail: { EmptyView() }
                }
            }
        }
        .background(K.bg)
        .pushedNav()
    }
}

struct TaskDetail: View {
    var id: String
    @Environment(Store.self) private var store
    @State private var viewport: CGFloat = 0

    private var item: WorkItem? { store.task(id) }

    private func meta(_ t: WorkItem) -> String {
        var parts = [t.status.words]
        if !t.desk && (t.status == .waiting || t.status == .blocked) { parts.append("on the Shelf") }
        if t.status == .working, !t.age.isEmpty { parts.append(t.age) }
        if t.status == .merging, let stage = t.queue?.stage { parts.append(stage) }
        if store.repo.machines > 1, let m = t.machine { parts.append(m) }
        parts.append(t.agent)
        return parts.joined(separator: " · ")
    }

    var body: some View {
        @Bindable var s = store
        if let t = item {
            VStack(spacing: 0) {
                OfflineBanner()
                if t.away {
                    Banner(icon: "moon.zzz", color: K.muted, background: K.panel, title: "\(t.awayMachine) is away", detail: "This is the task as last known")
                } else if t.asksInTerminal {
                    Banner(icon: "exclamationmark.circle", color: K.warn, background: K.warnTint, title: "Needs you", detail: "It asks in its terminal. Answer here, or at the Mac")
                } else if t.status == .needs {
                    Banner(icon: "exclamationmark.circle", color: K.warn, background: K.warnTint, title: "Needs you", detail: "Stopped \(t.age) ago, waiting for an answer")
                }
                if t.status == .failed {
                    Banner(icon: "xmark.circle", color: K.bad, background: K.badTint, title: "Merge failed", detail: t.failed ?? "The merge queue didn't land it")
                }
                if t.status == .merging, t.queue?.stage == "needs you" {
                    Banner(icon: "exclamationmark.circle", color: K.warn, background: K.warnTint, title: "The merge queue needs you", detail: t.queue?.why ?? "Ask the planner")
                }
                Hero(title: t.name) {
                    HStack(spacing: 6) {
                        Dot(status: t.status)
                        Text(meta(t))
                    }
                    .font(.system(size: 13))
                    .foregroundStyle(K.muted)
                    if let b = t.branch { Text(b).font(.mono(12)).foregroundStyle(K.muted) }
                    deskLine(t)
                }
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        if t.status == .blocked, let wait = store.repo.tasks.first(where: { $0.name == t.after }) {
                            Label2("Waits for")
                            NavigationLink(value: wait.id) {
                                Card {
                                    HStack(spacing: 9) {
                                        Dot(status: wait.status)
                                        VStack(alignment: .leading, spacing: 0) {
                                            Text(wait.name).foregroundStyle(K.text)
                                            Text("\(wait.status.words.lowercased()) on the \(wait.desk ? "Desk" : "Shelf"), not ready yet").font(.system(size: 13)).foregroundStyle(K.muted)
                                        }
                                        Spacer(minLength: 0)
                                        ChevronRight()
                                    }
                                }
                            }
                            .buttonStyle(.plain)
                        }
                        if let first = t.firstMessage {
                            Label2("First message")
                            Card { Text(rich(first)).font(.system(size: 15)) }
                        }
                        ForEach(t.thread) { ThreadRow(message: $0) }
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 14)
                    .frame(maxWidth: .infinity, minHeight: viewport, alignment: t.thread.isEmpty ? .topLeading : .bottomLeading)
                    .tapDismissesKeyboard()
                }
                .onGeometryChange(for: CGFloat.self, of: \.size.height) { viewport = $0 }
                .defaultScrollAnchor(t.thread.isEmpty ? .top : .bottom)
                .scrollDismissesKeyboard(.interactively)
            }
            .background(K.bg)
            .safeAreaInset(edge: .bottom, spacing: 0) {
                Composer(placeholder: t.status == .needs && !t.asksInTerminal ? "Answer the task" : "Message this task") { store.message(task: id, text: $0) }
            }
            .pushedNav()
            .task(id: id) { await store.read(id) }
            .sheet(isPresented: Binding(get: { store.fullFor == id }, set: { if !$0 { store.fullFor = nil } })) { FullDesk() }
        }
    }

    @ViewBuilder private func deskLine(_ t: WorkItem) -> some View {
        if t.status == .merging {
            Text(t.queuePlace.isEmpty ? "In the merge queue" : "In the merge queue · \(t.queuePlace)").font(.system(size: 13)).foregroundStyle(K.muted)
        } else if t.desk {
            Text(deskWords(t)).font(.system(size: 13)).foregroundStyle(K.muted)
        } else {
            PrimaryButton(title: t.picking ? "Moving…" : "Move to Desk", off: t.status == .blocked || !store.live || t.picking) { store.pick(id) }
                .padding(.top, 6)
                .accessibilityIdentifier("pick")
            if t.away, t.status != .blocked {
                Text("It starts when \(t.awayMachine) is back").font(.system(size: 13)).foregroundStyle(K.muted)
            }
        }
    }

    private func deskWords(_ t: WorkItem) -> String {
        if t.away { return t.starts ? "On the Desk · starts when \(t.awayMachine) is back" : "On the Desk" }
        return t.why.map { "On the Desk · didn't start: \($0)" } ?? "On the Desk"
    }
}

struct Label2: View {
    var text: String
    init(_ text: String) { self.text = text }
    var body: some View { Text(text).font(.system(size: 12)).foregroundStyle(K.muted).padding(.bottom, -8) }
}

struct ThreadRow: View {
    var message: Message
    @Environment(Store.self) private var store

    var body: some View {
        if !message.said.isEmpty {
            VStack(alignment: .leading, spacing: 12) {
                Label2("It said, \(message.time)")
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(message.said) { ChatRow(item: $0) }
                }
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("last-words")
            }
        } else if message.you {
            VStack(alignment: .trailing, spacing: 2) {
                Text("you · \(message.time)").font(.system(size: 12)).foregroundStyle(K.muted)
                MyBubble(text: message.text)
                ReceiptLine(receipt: message.receipt).padding(.top, 2)
                if message.receipt == .dayOld {
                    HStack(spacing: 12) {
                        Button("Discard") { store.resendAged(message.id, keep: false) }
                        Button("Keep waiting") { store.resendAged(message.id, keep: true) }
                    }
                    .font(.system(size: 13, weight: .semibold))
                }
            }
            .frame(maxWidth: .infinity, alignment: .trailing)
        } else {
            VStack(alignment: .leading, spacing: 2) {
                Text("\(message.from) · \(message.time)").font(.system(size: 12)).foregroundStyle(K.muted)
                Card { Text(verbatim: message.text).font(.system(size: 15)) }
            }
        }
    }
}

struct SheetHead: View {
    var title: String
    var detail: String

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title).font(.system(size: 17, weight: .bold))
            Text(detail).font(.system(size: 13)).foregroundStyle(K.muted)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 16)
        .padding(.top, 24)
        .padding(.bottom, 8)
    }
}

struct SheetCancel: View {
    var action: () -> Void

    var body: some View {
        Button("Cancel", action: action)
            .font(.system(size: 15, weight: .semibold))
            .frame(maxWidth: .infinity)
            .padding(.vertical, 12)
    }
}

struct FullDesk: View {
    @Environment(Store.self) private var store

    var body: some View {
        VStack(spacing: 0) {
            SheetHead(title: "The Desk is full", detail: "Move one to the Shelf to make room.")
            ForEach(store.onDesk) { t in
                Button { store.shelve(t.id) } label: {
                    Row(title: t.name, sub: t.line(naming: store.repo.machines > 1)) { Dot(status: t.status) } trail: { EmptyView() }
                }
                .buttonStyle(.plain)
            }
            SheetCancel { store.fullFor = nil }
            Spacer(minLength: 0)
        }
        .presentationDetents([.height(300)])
        .presentationBackground(K.panel)
    }
}
