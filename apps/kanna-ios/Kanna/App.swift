import SwiftUI

@main
struct KannaApp: App {
    @State private var live = Store.launch()
    @State private var demo: Store?
    @Environment(\.scenePhase) private var phase

    private var store: Store { demo ?? live }

    var body: some Scene {
        WindowGroup {
            Root()
                .environment(store)
                .environment(\.demo) { on in
                    demo = on ? Store.demo() : nil
                    store.foreground(true)
                }
                .tint(K.accent)
                .onChange(of: phase, initial: true) {
                    if phase != .inactive { store.foreground(phase == .active) }
                }
        }
    }
}

extension EnvironmentValues {
    @Entry var demo: (Bool) -> Void = { _ in }
}

struct MainTabs: View {
    @Environment(Store.self) private var store

    var body: some View {
        @Bindable var s = store
        TabView(selection: Binding(get: { store.tab }, set: { store.select($0) })) {
            Tab("Chat", systemImage: "bubble.left", value: AppTab.chat) {
                NavigationStack { ChatView() }
            }
            Tab("Shelf", systemImage: "tray", value: AppTab.shelf) {
                NavigationStack(path: $s.shelfPath) {
                    ShelfView().navigationDestination(for: String.self) { TaskDetail(id: $0) }
                }
            }
            Tab("Quiz", systemImage: "map", value: AppTab.quiz) {
                NavigationStack(path: $s.quizPath) {
                    QuizHome().navigationDestination(for: String.self) { SubsystemView(name: $0) }
                }
            }
            Tab("Stats", systemImage: "chart.bar", value: AppTab.stats) {
                NavigationStack { StatsView() }
            }
            Tab("Machines", systemImage: "desktopcomputer", value: AppTab.machines) {
                NavigationStack {
                    MachinesView().navigationDestination(for: MachineRoute.self) { route in
                        switch route {
                        case .machine(let name): MachineDetail(name: name)
                        case .without: WithoutRepoView()
                        }
                    }
                }
            }
        }
        .overlay {
            if store.showChipPop {
                ZStack(alignment: .top) {
                    Color.black.opacity(0.001).onTapGesture { store.showChipPop = false }
                    ConnectionPop()
                        .padding(.leading, 56)
                        .padding(.trailing, 12)
                        .padding(.top, 52)
                }
                .transition(.opacity)
            }
        }
        .animation(.snappy, value: store.showChipPop)
        .sheet(isPresented: $s.showRepos) { RepoSheet() }
        .fullScreenCover(isPresented: $s.roundOpen) { RoundView() }
        .alert("Couldn't do that", isPresented: Binding(get: { store.pickError != nil }, set: { if !$0 { store.pickError = nil } })) {
            Button("OK", role: .cancel) {}
        } message: {
            Text(store.pickError ?? "")
        }
        .onChange(of: store.tab) { store.afterTabChange() }
    }
}

struct Root: View {
    @Environment(Store.self) private var store

    var body: some View {
        @Bindable var s = store
        Group {
            if store.paired {
                MainTabs()
            } else {
                PairingFlow()
            }
        }
    }
}
