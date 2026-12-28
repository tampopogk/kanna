import SwiftUI

extension Status {
    var words: String {
        switch self {
        case .working: "Working"
        case .needs: "Needs you"
        case .idle: "Idle"
        case .ready: "Ready"
        case .conflicts: "Conflicts"
        case .stale: "Stale"
        case .stopped: "Stopped"
        case .waiting: "Not started"
        case .blocked: "Blocked"
        case .merging: "Merging"
        case .failed: "Merge failed"
        }
    }
}

struct Dot: View {
    var status: Status

    var body: some View {
        ZStack {
            switch status {
            case .working: Circle().fill(K.accent)
            case .needs: Circle().fill(K.warn)
            case .idle: Circle().fill(K.ok)
            case .ready: Circle().fill(K.ok).padding(0).overlay(Circle().stroke(K.okTint, lineWidth: 2).padding(-2))
            case .stale, .conflicts: Circle().fill(K.machine)
            case .stopped, .waiting: Circle().strokeBorder(K.muted, lineWidth: 1.5)
            case .blocked: Circle().strokeBorder(K.muted, style: StrokeStyle(lineWidth: 1.5, dash: [1.5, 1.5]))
            case .merging: Circle().strokeBorder(K.ok, lineWidth: 1.5).overlay(Circle().fill(K.ok).padding(2.5))
            case .failed: Circle().fill(K.bad)
            }
        }
        .frame(width: 10, height: 10)
    }
}

struct OfflineDot: View {
    var body: some View { Circle().fill(K.bad).frame(width: 10, height: 10) }
}

struct ConnectingDot: View {
    var body: some View { Circle().strokeBorder(K.muted, style: StrokeStyle(lineWidth: 1.5, dash: [2, 2])).frame(width: 10, height: 10) }
}

struct Chip: View {
    var path: LinkPath
    var on = false
    var demo = false

    private var content: (String, String) {
        if demo { return ("play.circle", "Demo") }
        return switch path {
        case .lan: ("circle.fill", "Direct · LAN")
        case .net: ("circle.fill", "Direct · internet")
        case .relay: ("point.3.connected.trianglepath.dotted", "Relayed")
        case .connecting: ("arrow.triangle.2.circlepath", "Connecting…")
        case .off: ("wifi.slash", "Offline")
        }
    }

    var body: some View {
        HStack(spacing: 5) {
            Image(systemName: content.0)
                .font(.system(size: path == .lan || path == .net ? 7 : 11, weight: .semibold))
                .foregroundStyle(path == .lan || path == .net ? K.ok : path == .relay ? K.machine : path == .connecting ? K.muted : K.bad)
            Text(content.1)
        }
        .font(.system(size: 12, weight: .medium))
        .lineLimit(1)
        .fixedSize()
        .foregroundStyle(path == .relay ? K.machine : path == .off ? K.bad : K.muted)
        .padding(.vertical, 3)
        .padding(.leading, 7)
        .padding(.trailing, 9)
        .background(path == .off ? K.badTint : K.panel, in: Capsule())
        .overlay(Capsule().stroke(on ? K.accent : .clear, lineWidth: 1.5))
    }
}

struct ChipButton: View {
    @Environment(Store.self) private var store

    var body: some View {
        Button { store.showChipPop.toggle() } label: { Chip(path: store.plannerPath, on: store.showChipPop, demo: store.demo) }
            .buttonStyle(.plain)
            .accessibilityIdentifier("chip")
            .accessibilityValue(store.live ? "live" : store.connecting ? "connecting" : "offline")
    }
}

struct ConnectionPop: View {
    @Environment(Store.self) private var store
    @Environment(\.demo) private var demo

    private var machine: String { store.repo.plannerMachine }

    private var title: String {
        switch store.plannerPath {
        case .lan: "Direct · LAN"
        case .net: "Direct · internet"
        case .relay: "Relayed"
        case .connecting: "Connecting"
        case .off: "Offline"
        }
    }

    private var about: String {
        switch store.plannerPath {
        case .lan: "On the same network as this phone, with nothing between you."
        case .net: "A direct path across the internet, encrypted end to end."
        case .relay: "Through your relay, encrypted end to end: it passes bytes on and can't read them."
        case .connecting: store.lastSeen == nil ? "Reaching it. What you write is sent once connected." : "Reaching it again. What you see is from \(store.asOf), and what you write is sent once connected."
        case .off: store.noNetwork ? "This phone has no network." : store.outdated ?? (store.timedOut ? "No answer in 20 s. It may be asleep. Last seen \(store.asOf)." : "It may be asleep. Last seen \(store.asOf).")
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if store.demo {
                Text("A demo").font(.system(size: 15, weight: .semibold))
                Text("Sample repos, tasks and answers, on this phone: no machine is connected. Pair with one of your machines to use your own.")
                    .font(.system(size: 13.5)).foregroundStyle(K.muted).fixedSize(horizontal: false, vertical: true).padding(.bottom, 4)
                Button("End the demo") { demo(false) }
                    .font(.system(size: 13))
                    .accessibilityIdentifier("end-demo")
            } else {
                status
            }
        }
        .padding(.horizontal, 13)
        .padding(.vertical, 11)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(K.card, in: RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(K.line))
        .shadow(color: .black.opacity(0.35), radius: 14, y: 12)
    }

    @ViewBuilder private var status: some View {
        Text("\(machine) · \(title)").font(.system(size: 15, weight: .semibold))
        Text(about).font(.system(size: 13.5)).foregroundStyle(K.muted).fixedSize(horizontal: false, vertical: true).padding(.bottom, 4)
        if store.live {
            KeyValue(key: "Round trip", value: "\(store.milliseconds(machine)) ms")
            KeyValue(key: "Direct path", value: store.plannerPath == .relay ? "Trying" : "In use")
        }
        if store.fixture {
            Button(store.offline ? "Bring the link back" : "Drop the link") { store.flipFixtureLink() }
                .font(.system(size: 13))
                .accessibilityIdentifier("fixture-link")
        }
    }
}

struct KeyValue: View {
    var key: String
    var value: String

    var body: some View {
        HStack {
            Text(key).foregroundStyle(K.muted)
            Spacer()
            Text(value)
        }
        .font(.system(size: 13))
        .padding(.vertical, 2)
    }
}

struct PlannerSub: View {
    @Environment(Store.self) private var store

    private func minutes(_ since: Date, _ now: Date) -> String {
        let m = Int(now.timeIntervalSince(since)) / 60
        return m > 0 ? " · \(m)m" : ""
    }

    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { context in
            HStack(spacing: 6) {
                if store.offline {
                    Text("Planner · last seen \(store.asOf)")
                } else if store.connecting, store.slow {
                    ConnectingDot(); Text("Planner · connecting")
                } else {
                    switch store.repo.planner {
                    case .idle: Dot(status: .idle); Text("Planner · idle")
                    case .working(let d): Dot(status: .working); Text("Planner · working" + minutes(d, context.date))
                    case .elsewhere(let d): Dot(status: .working); Text("Planner · working" + minutes(d, context.date))
                    case .asks: Dot(status: .needs); Text("Planner · asks you")
                    case .stopped: Dot(status: .stopped); Text("Planner · not running")
                    case .starting: Dot(status: .waiting); Text("Planner · starting on \(store.repo.plannerMachine)")
                    case .blocked: Dot(status: .needs); Text("Planner · needs you on \(store.repo.plannerMachine)")
                    }
                }
            }
        }
    }
}

struct RepoNav<Sub: View>: ViewModifier {
    @Environment(Store.self) private var store
    @ViewBuilder var sub: () -> Sub

    func body(content: Content) -> some View {
        content
            .navigationBarTitleDisplayMode(.inline)
            .solidBar()
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    Button { store.showRepos = true } label: {
                        VStack(alignment: .leading, spacing: 0) {
                            HStack(spacing: 3) {
                                Text(store.repo.name).font(.system(size: 17, weight: .semibold)).foregroundStyle(K.text).lineLimit(1).truncationMode(.tail)
                                Image(systemName: "chevron.down").font(.system(size: 10, weight: .bold)).foregroundStyle(K.muted)
                            }
                            .frame(maxWidth: 210, alignment: .leading)
                            sub().font(.system(size: 12)).foregroundStyle(K.muted).lineLimit(1).fixedSize()
                        }
                        .fixedSize()
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("repo-switcher")
                }
                .sharedBackgroundVisibility(.hidden)
                ToolbarItem(placement: .topBarTrailing) { ChipButton() }
                    .sharedBackgroundVisibility(.hidden)
            }
    }
}

extension View {
    func repoNav<Sub: View>(@ViewBuilder sub: @escaping () -> Sub) -> some View { modifier(RepoNav(sub: sub)) }
    func repoNav() -> some View { modifier(RepoNav { EmptyView() }) }

    func tapDismissesKeyboard() -> some View {
        contentShape(Rectangle()).simultaneousGesture(TapGesture().onEnded {
            UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
        })
    }

    func solidBar() -> some View {
        toolbarBackground(K.bg, for: .navigationBar)
            .toolbarBackgroundVisibility(.visible, for: .navigationBar)
    }

    func pushedNav(chip: Bool = true) -> some View {
        navigationBarTitleDisplayMode(.inline)
            .solidBar()
            .toolbar {
                if chip {
                    ToolbarItem(placement: .topBarTrailing) { ChipButton() }
                        .sharedBackgroundVisibility(.hidden)
                }
            }
    }

    func offlineSub(_ store: Store, _ fallback: String? = nil) -> some View {
        repoNav {
            if !store.live, store.offline || store.slow { Text("As of \(store.asOf)") } else if let fallback { Text(fallback) }
        }
    }
}

struct OfflineBanner: View {
    @Environment(Store.self) private var store
    var detail: String?
    var connectingDetail: String?

    var body: some View {
        if store.offline {
            Banner(icon: "wifi.slash", color: K.bad, background: K.badTint,
                   title: store.noNetwork ? "No network" : store.outdated != nil ? "Kanna versions don't match" : "Can't reach \(store.repo.plannerMachine)",
                   detail: detail ?? (store.noNetwork ? "This phone is offline. What you write waits." : store.outdated.map { "\($0). What you write waits." } ?? "Last seen \(store.asOf). It may be asleep."))
        } else if store.connecting, store.slow {
            Banner(icon: "arrow.triangle.2.circlepath", color: K.muted, background: K.panel,
                   title: "Connecting to \(store.repo.plannerMachine)",
                   detail: connectingDetail ?? (store.lastSeen == nil ? "What you write is sent once connected." : "Showing what it had at \(store.asOf). What you write is sent once connected."))
        }
    }
}

struct Banner: View {
    var icon: String
    var color: Color
    var background: Color
    var title: String
    var detail: String

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: icon).foregroundStyle(color).font(.system(size: 15, weight: .medium)).frame(width: 18).padding(.top, 1)
            VStack(alignment: .leading, spacing: 0) {
                Text(title).font(.system(size: 13))
                Text(detail).font(.system(size: 12.5)).foregroundStyle(K.muted)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 9)
        .frame(maxWidth: .infinity)
        .background(background, ignoresSafeAreaEdges: [])
    }
}

struct Row<Lead: View, Trail: View>: View {
    var title: String
    var styled: AttributedString?
    var sub: AttributedString?
    var divider = true
    @ViewBuilder var lead: () -> Lead
    @ViewBuilder var trail: () -> Trail

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 11) {
                lead()
                VStack(alignment: .leading, spacing: 0) {
                    Text(styled ?? AttributedString(title)).font(.system(size: 15, weight: .medium)).foregroundStyle(K.text).lineLimit(1)
                    if let sub { Text(sub).font(.system(size: 13)).foregroundStyle(K.muted).lineLimit(1) }
                }
                Spacer(minLength: 0)
                trail()
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 9)
            .contentShape(Rectangle())
            if divider { K.line.frame(height: 1) }
        }
    }
}

struct ChevronRight: View {
    var body: some View {
        Image(systemName: "chevron.right").font(.system(size: 12, weight: .semibold)).foregroundStyle(K.muted)
    }
}

struct GroupHead: View {
    var title: String
    var count = ""

    var body: some View {
        HStack {
            Text(title).fontWeight(.semibold).foregroundStyle(K.text)
            Spacer()
            Text(count)
        }
        .font(.system(size: 13))
        .foregroundStyle(K.muted)
        .padding(.horizontal, 16)
        .padding(.top, 14)
        .padding(.bottom, 5)
    }
}

struct Composer: View {
    var placeholder: String
    var disabled = false
    var onSend: (String) -> Void
    @State private var text = ""
    @FocusState private var focused: Bool

    private var ready: Bool { !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    var body: some View {
        HStack(alignment: .bottom, spacing: 8) {
            TextField(placeholder, text: $text, axis: .vertical)
                .lineLimit(1...5)
                .focused($focused)
                .font(.system(size: 15))
                .padding(.horizontal, 14)
                .padding(.vertical, 9)
                .background(K.panel, in: RoundedRectangle(cornerRadius: 19))
                .overlay(RoundedRectangle(cornerRadius: 19).stroke(K.line))
                .accessibilityIdentifier("composer")
            Button {
                let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
                guard !t.isEmpty else { return }
                text = ""
                onSend(t)
            } label: {
                Image(systemName: "arrow.up")
                    .font(.system(size: 16, weight: .semibold))
                    .frame(width: 38, height: 38)
                    .background(ready ? K.accent : K.panel2, in: Circle())
                    .foregroundStyle(ready ? K.onAccent : K.muted)
            }
            .buttonStyle(.plain)
            .disabled(!ready)
            .accessibilityIdentifier("send")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }
}

struct ReceiptLine: View {
    var receipt: Receipt

    private var content: (Bool, String)? {
        switch receipt {
        case .none: nil
        case .sent: (false, "Sent")
        case .read: (false, "Read")
        case .waitingTurn: (true, "Waiting for its turn to end")
        case .waitingQuestion: (true, "Waits until the question is answered")
        case .waitingPlanner: (true, "Waiting for the planner")
        case .waitingStart: (true, "Waits until it starts")
        case .waitingMachine(let m): (true, "Sends when \(m) is back")
        case .waitingLink: (true, "Sends once connected")
        case .dayOld: (true, "A day old, not sent")
        }
    }

    var body: some View {
        if let content {
            HStack(spacing: 4) {
                if content.0 { Image(systemName: "clock").font(.system(size: 10, weight: .semibold)) }
                Text(content.1)
            }
            .font(.system(size: 11.5))
            .foregroundStyle(K.muted)
        }
    }
}

struct MyBubble: View {
    var text: String

    var body: some View {
        Text(rich(text))
            .font(.system(size: 15))
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(K.tint, in: UnevenRoundedRectangle(topLeadingRadius: 16, bottomLeadingRadius: 16, bottomTrailingRadius: 5, topTrailingRadius: 16))
    }
}

struct Pulse: View {
    @State private var phase = 0

    var body: some View {
        HStack(spacing: 3) {
            ForEach(0..<3) { i in
                Circle().fill(K.machine).frame(width: 6, height: 6).opacity(phase == i ? 1 : phase == (i + 2) % 3 ? 0.6 : 0.3)
            }
        }
        .onReceive(Timer.publish(every: 0.4, on: .main, in: .common).autoconnect()) { _ in
            withAnimation(.easeInOut(duration: 0.3)) { phase = (phase + 1) % 3 }
        }
    }
}

struct Working: View {
    var text: String

    var body: some View {
        HStack(spacing: 8) {
            Pulse()
            Text(text).font(.system(size: 14)).foregroundStyle(K.muted)
        }
    }
}

struct PrimaryButton: View {
    var title: String
    var primary = false
    var off = false
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 15, weight: .semibold))
                .frame(maxWidth: .infinity)
                .padding(10)
                .background(primary ? K.accent : K.panel2, in: RoundedRectangle(cornerRadius: 12))
                .foregroundStyle(off ? K.muted : primary ? K.onAccent : K.accent)
                .opacity(off ? 0.42 : 1)
        }
        .buttonStyle(.plain)
        .disabled(off)
    }
}

struct StartBanner: View {
    var title: String
    var detail: String
    var calm = false
    var chevron = true

    var body: some View {
        HStack {
            VStack(alignment: .leading, spacing: 0) {
                Text(title).font(.system(size: 16, weight: .bold))
                Text(detail).font(.system(size: 13)).opacity(calm ? 1 : 0.85).foregroundStyle(calm ? K.muted : K.onAccent)
            }
            Spacer(minLength: 0)
            if chevron { Image(systemName: "chevron.right").font(.system(size: 14, weight: .semibold)) }
        }
        .foregroundStyle(calm ? K.text : K.onAccent)
        .padding(.horizontal, 14)
        .padding(.vertical, 11)
        .background(calm ? K.panel : K.accent, in: RoundedRectangle(cornerRadius: 14))
    }
}

struct Hero<Extra: View>: View {
    var title: String
    @ViewBuilder var extra: () -> Extra

    var body: some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title).font(.system(size: 21, weight: .bold)).foregroundStyle(K.text)
            extra()
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 10)
        .overlay(alignment: .bottom) { K.line.frame(height: 1) }
    }
}

struct Card<Content: View>: View {
    @ViewBuilder var content: () -> Content

    var body: some View {
        content()
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .background(K.panel, in: RoundedRectangle(cornerRadius: 12))
    }
}

struct RepoSheet: View {
    @Environment(Store.self) private var store
    @Environment(\.demo) private var demo
    @State private var path: [String] = []
    @State private var detent = PresentationDetent.large

    static let recent = 4
    static let allPast = 5

    private var few: Bool { store.repos.count <= Self.allPast }
    private var shown: [Repo] { few ? store.reposByUse : Array(store.reposByUse.prefix(Self.recent)) }
    private var height: CGFloat { 64 + CGFloat(shown.count + (few ? 0 : 1)) * 51 + 50 }
    private var fits: PresentationDetent { .height(height) }

    var body: some View {
        NavigationStack(path: $path) {
            recent
                .navigationTitle(few ? "Projects" : "Recent")
                .toolbarVisibility(.hidden, for: .navigationBar)
                .navigationDestination(for: String.self) { _ in AllRepos() }
        }
        .tint(K.accent)
        .task { store.refreshBusy() }
        .onAppear { detent = fits }
        .onChange(of: path) { detent = path.isEmpty ? fits : .large }
        .presentationDetents([fits, .large], selection: $detent)
        .presentationDragIndicator(.visible)
        .presentationBackground(K.panel)
    }

    private var recent: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text(few ? "Projects" : "Recent").font(.system(size: 17, weight: .bold))
                Text(few ? "From your machines" : "Opened on this phone").font(.system(size: 13)).foregroundStyle(K.muted)
            }
            .padding(.horizontal, 16).padding(.top, 22).padding(.bottom, 6)
            ForEach(shown) { repo in
                Button { store.selectRepo(repo.id) } label: { RepoRow(repo: repo, check: repo.id == store.currentID) }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("repo-\(repo.id)")
            }
            if !few { allRow }
            Spacer(minLength: 0)
            Button(store.demo ? "End the demo" : "Pair with another machine") { store.showRepos = false; if store.demo { demo(false) } else { store.forgetPairing() } }
                .font(.system(size: 15))
                .frame(maxWidth: .infinity)
                .padding(.vertical, 14)
                .accessibilityIdentifier("pair-again")
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(K.panel)
    }

    private var allRow: some View {
        let waiting = store.repos.filter { repo in store.needsYou(repo) && !shown.contains { $0.id == repo.id } }
        var sub = AttributedString(waiting.isEmpty ? "Search or scroll, A to Z" : "\(waiting.map(\.name).joined(separator: ", ")) \(waiting.count == 1 ? "needs" : "need") you")
        if !waiting.isEmpty { sub.foregroundColor = K.warn }
        var title = AttributedString("All \(store.repos.count) projects")
        title.foregroundColor = K.accent
        return Button { path = ["all"] } label: {
            Row(title: "", styled: title, sub: sub) { Color.clear.frame(width: 10, height: 10) } trail: { ChevronRight() }
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("all-repos")
    }
}

struct AllRepos: View {
    @Environment(Store.self) private var store
    @State private var query = ""

    private var hits: [Repo] {
        let q = query.trimmingCharacters(in: .whitespaces)
        return store.repos
            .filter { q.isEmpty || $0.name.localizedCaseInsensitiveContains(q) || $0.plannerMachine.localizedCaseInsensitiveContains(q) }
            .sorted { ($0.name.lowercased(), $0.plannerMachine) < ($1.name.lowercased(), $1.plannerMachine) }
    }

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 0) {
                ForEach(hits) { repo in
                    Button { store.selectRepo(repo.id) } label: { RepoRow(repo: repo, check: repo.id == store.currentID, query: query) }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("repo-\(repo.id)")
                }
                if hits.isEmpty {
                    Text("No project or machine matches “\(query)”").font(.system(size: 14)).foregroundStyle(K.muted).padding(16)
                }
            }
        }
        .background(K.panel)
        .navigationTitle("All projects")
        .navigationBarTitleDisplayMode(.inline)
        .toolbarBackground(K.panel, for: .navigationBar)
        .searchable(text: $query, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search \(store.repos.count) projects or machines")
        .onSubmit(of: .search) { if let first = hits.first { store.selectRepo(first.id) } }
    }
}

struct RepoRow: View {
    var repo: Repo
    var check = false
    var query = ""
    @Environment(Store.self) private var store

    private var current: Bool { repo.plannerKey == store.repo.plannerKey }
    private var down: Bool { current ? store.offline : repo.down }

    private var title: AttributedString {
        var name = AttributedString(repo.name)
        let q = query.trimmingCharacters(in: .whitespaces)
        if !q.isEmpty, let range = name.range(of: q, options: .caseInsensitive) { name[range].foregroundColor = K.accent }
        guard store.repos.filter({ $0.name == repo.name }).count > 1 else { return name }
        var machine = AttributedString(" · \(repo.plannerMachine)")
        machine.foregroundColor = K.muted
        machine.font = .system(size: 15)
        return name + machine
    }

    private var line: AttributedString {
        if current, store.connecting { return AttributedString("Connecting to \(repo.plannerMachine)") }
        if down { return AttributedString("Offline · \(repo.plannerMachine) last seen \(current ? store.asOf : repo.lastSeen)") }
        let busy = store.busy[repo.id, default: []].sorted { $0.machine < $1.machine }
        var needs: [String] = []
        if repo.planner == .asks { needs.append("Planner asks you") }
        if repo.planner == .blocked { needs.append("Planner needs you") }
        needs += busy.filter { $0.needs > 0 }.map { "\($0.needs) \($0.needs == 1 ? "needs" : "need") you on \($0.machine)" }
        let working = busy.filter { $0.working > 0 }.map { "\($0.working) working on \($0.machine)" }
        if !needs.isEmpty || !working.isEmpty {
            var warn = AttributedString(needs.joined(separator: " · "))
            warn.foregroundColor = K.warn
            let rest = AttributedString(working.joined(separator: " · "))
            if needs.isEmpty { return rest }
            if working.isEmpty { return warn }
            return warn + AttributedString(" · ") + rest
        }
        if case .working(let d) = repo.planner {
            let m = Int(Date().timeIntervalSince(d)) / 60
            return AttributedString(m > 0 ? "Working · \(m)m" : "Working")
        }
        return AttributedString(repo.lastLine.isEmpty ? "On \(repo.plannerMachine)" : repo.lastLine)
    }

    var body: some View {
        Row(title: repo.name, styled: title, sub: line) {
            if down {
                OfflineDot()
            } else if current, store.connecting {
                ConnectingDot()
            } else {
                switch repo.planner {
                case .idle: Dot(status: .idle)
                case .working, .elsewhere: Dot(status: .working)
                case .asks, .blocked: Dot(status: .needs)
                case .stopped, .starting: Dot(status: .stopped)
                }
            }
        } trail: {
            if check { Image(systemName: "checkmark").foregroundStyle(K.accent).font(.system(size: 15, weight: .semibold)) }
        }
    }
}
