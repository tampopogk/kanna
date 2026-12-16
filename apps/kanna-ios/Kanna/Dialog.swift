import SwiftUI

struct DialogOption: Codable, Equatable {
    var label: String
    var description: String?
}

struct DialogQuestion: Codable, Equatable {
    var header: String?
    var question: String
    var multi: Bool?
    var options: [DialogOption]

    var several: Bool { multi == true }
    var name: String { header.flatMap { $0.isEmpty ? nil : $0 } ?? question }
}

struct DialogAnswer: Equatable {
    var choices: [String] = []
    var text: String?

    var shown: [String] { choices + [text].compactMap { $0 } }

    var wire: [String: Any] {
        var value: [String: Any] = ["choices": choices]
        if let text { value["text"] = text }
        return value
    }
}

enum DialogState: String {
    case open, touched, sending, stopped, answered, declined, gone, failed

    var unsettled: Bool { [.open, .touched, .sending, .stopped, .failed].contains(self) }
}

struct DialogDraft: Equatable {
    var step = 0
    var picks: [Set<String>]
    var other: [Bool]
    var words: [String]
    var error: String?

    init(_ questions: [DialogQuestion]) {
        picks = questions.map { _ in [] }
        other = questions.map { _ in false }
        words = questions.map { _ in "" }
    }

    func answer(_ n: Int, _ question: DialogQuestion) -> DialogAnswer? {
        let text = words[n].split(whereSeparator: \.isWhitespace).joined(separator: " ")
        if other[n], text.isEmpty { return nil }
        let answer = DialogAnswer(choices: question.options.map(\.label).filter(picks[n].contains), text: other[n] ? text : nil)
        return answer.shown.isEmpty ? nil : answer
    }

    mutating func pick(_ n: Int, _ question: DialogQuestion, _ label: String) {
        if question.several {
            if picks[n].remove(label) == nil { picks[n].insert(label) }
        } else {
            picks[n] = [label]
            other[n] = false
            step = n + 1
        }
    }

    mutating func pickOther(_ n: Int, _ question: DialogQuestion) {
        if question.several {
            other[n].toggle()
        } else {
            picks[n] = []
            other[n] = true
        }
    }
}

struct Dialog: Equatable {
    var id: String
    var seq: Int
    var task: String?
    var who: String
    var machine: String
    var state: DialogState
    var byPhone: Bool
    var questions: [DialogQuestion]
    var answers: [[String]]
    var ended: Double?

    init?(_ item: Item, id: String, task: String? = nil, who: String, machine: String, here: Bool = true) {
        guard item.kind == "dialog", let questions = item.doc.questions, !questions.isEmpty else { return nil }
        self.id = id
        seq = item.seq
        self.task = task
        self.who = who
        self.machine = machine
        let state = DialogState(rawValue: item.doc.state ?? "") ?? .gone
        self.state = state.unsettled && !here ? .gone : state
        byPhone = item.doc.by == "phone"
        self.questions = questions
        answers = item.doc.answers ?? []
        ended = item.doc.ended
    }
}

struct DialogCard: View {
    var dialog: Dialog
    @Environment(Store.self) private var store
    @FocusState private var writing: Bool

    private var draft: DialogDraft { store.draft(dialog) }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            switch dialog.state {
            case .open, .stopped:
                head
                asking(off: false)
            case .touched:
                head
                asking(off: true)
                Text("Someone has started answering this in the terminal on \(dialog.machine). Finish it there.")
                    .font(.system(size: 13))
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(12)
                    .background(K.warnTint)
            case .sending:
                head
                K.line.frame(height: 1)
                Working(text: "Answering in its terminal on \(dialog.machine)").padding(12)
            case .failed:
                head
                VStack(alignment: .leading, spacing: 3) {
                    fold("xmark", K.bad, "Couldn't answer from here")
                    Text("The terminal on \(dialog.machine) didn't take the answers. Answer it there.").font(.system(size: 14))
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 12)
            case .answered:
                VStack(alignment: .leading, spacing: 4) {
                    fold(dialog.byPhone ? "checkmark" : "apple.terminal", dialog.byPhone ? K.ok : K.machine, ended(dialog.byPhone ? "You answered on the phone" : "Answered at the Mac"))
                    ForEach(Array(dialog.questions.enumerated()), id: \.offset) { n, question in
                        (Text("\(question.name): ").foregroundColor(K.muted) + Text(n < dialog.answers.count ? dialog.answers[n].joined(separator: ", ") : "").fontWeight(.medium))
                            .font(.system(size: 14))
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                .padding(12)
            case .declined:
                fold("xmark", K.muted, ended("Declined at the Mac")).padding(12)
            case .gone:
                fold("xmark", K.muted, "No longer asked").padding(12)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(K.panel)
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(K.line))
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("dialog-\(dialog.state.rawValue)")
    }

    private func ended(_ words: String) -> String {
        guard let at = dialog.ended else { return words }
        return "\(words) · \(Store.clock.string(from: Date(timeIntervalSince1970: at)))"
    }

    private func fold(_ icon: String, _ color: Color, _ words: String) -> some View {
        HStack(spacing: 6) {
            Image(systemName: icon).font(.system(size: 11, weight: .semibold)).foregroundStyle(color)
            Text(words).font(.system(size: 13)).foregroundStyle(K.muted)
        }
    }

    private var head: some View {
        fold("apple.terminal", K.muted, "Asked in its terminal · \(dialog.who) on \(dialog.machine)")
            .lineLimit(1)
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
    }

    private func change(_ apply: (inout DialogDraft) -> Void) {
        var next = draft
        next.error = nil
        apply(&next)
        store.drafts[dialog.id] = next
    }

    private func go(_ step: Int) {
        hideKeyboard()
        withAnimation(.snappy) { change { $0.step = step } }
    }

    private func hideKeyboard() {
        writing = false
        UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
    }

    @ViewBuilder private func asking(off: Bool) -> some View {
        let step = min(draft.step, dialog.questions.count)
        steps(step, off: off)
        if step < dialog.questions.count {
            question(step, off: off)
        } else {
            review
        }
        if !off {
            K.line.frame(height: 1)
            footer(step)
        }
    }

    private func reachable(_ step: Int) -> Bool {
        (0..<step).allSatisfy { draft.answer($0, dialog.questions[$0]) != nil }
    }

    private func steps(_ step: Int, off: Bool) -> some View {
        ScrollViewReader { reader in
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 5) {
                    ForEach(0..<(dialog.questions.count + 1), id: \.self) { n in
                        let last = n == dialog.questions.count
                        let done = !last && n != step && draft.answer(n, dialog.questions[n]) != nil
                        Button { go(n) } label: {
                            HStack(spacing: 4) {
                                if done { Image(systemName: "checkmark").font(.system(size: 9, weight: .bold)) }
                                Text(last ? "Submit" : dialog.questions[n].name).lineLimit(1)
                            }
                            .font(.system(size: 12.5, weight: .semibold))
                            .foregroundStyle(n == step ? K.onAccent : done ? K.ok : K.muted)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 4)
                            .background(n == step ? K.accent : K.panel2, in: Capsule())
                        }
                        .buttonStyle(.plain)
                        .disabled(off || !reachable(n))
                        .accessibilityIdentifier("step-\(n)")
                        .id(n)
                    }
                }
                .padding(.horizontal, 12)
            }
            .onChange(of: step) { withAnimation(.snappy) { reader.scrollTo(step, anchor: .center) } }
        }
        .padding(.bottom, 8)
    }

    @ViewBuilder private func question(_ n: Int, off: Bool) -> some View {
        let question = dialog.questions[n]
        VStack(alignment: .leading, spacing: 2) {
            Text(question.question).font(.system(size: 16, weight: .semibold)).fixedSize(horizontal: false, vertical: true)
            if question.several { Text("Choose any").font(.system(size: 13)).foregroundStyle(K.muted) }
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 8)
        ForEach(question.options, id: \.label) { option in
            K.line.frame(height: 1)
            choice(option.label, option.description, on: draft.picks[n].contains(option.label), several: question.several) {
                hideKeyboard()
                withAnimation(.snappy) { change { $0.pick(n, question, option.label) } }
            }
            .disabled(off)
        }
        K.line.frame(height: 1)
        choice("Something else", nil, on: draft.other[n], several: question.several) {
            change { $0.pickOther(n, question) }
            if !store.draft(dialog).other[n] { hideKeyboard() }
        }
        .disabled(off)
        if draft.other[n], !off {
            TextField("In your own words", text: Binding(get: { draft.words[n] }, set: { words in change { $0.words[n] = words } }))
                .font(.system(size: 15))
                .focused($writing)
                .onAppear { if draft.words[n].isEmpty { writing = true } }
                .submitLabel(.done)
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .background(K.bg, in: RoundedRectangle(cornerRadius: 9))
                .overlay(RoundedRectangle(cornerRadius: 9).stroke(K.accent))
                .padding(.leading, 42)
                .padding(.trailing, 12)
                .padding(.bottom, 10)
                .accessibilityIdentifier("own-words")
        }
    }

    private func choice(_ label: String, _ why: String?, on: Bool, several: Bool, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(alignment: .top, spacing: 10) {
                Image(systemName: several ? (on ? "checkmark.square.fill" : "square") : (on ? "largecircle.fill.circle" : "circle"))
                    .font(.system(size: 19))
                    .foregroundStyle(on ? K.accent : K.muted)
                    .frame(width: 20)
                VStack(alignment: .leading, spacing: 1) {
                    Text(label).font(.system(size: 15, weight: .semibold))
                    if let why, !why.isEmpty { Text(why).font(.system(size: 13)).foregroundStyle(K.muted) }
                }
                .multilineTextAlignment(.leading)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 10)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private var review: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("Review your answers").font(.system(size: 16, weight: .semibold))
            ForEach(Array(dialog.questions.enumerated()), id: \.offset) { n, question in
                VStack(alignment: .leading, spacing: 1) {
                    Text(question.question).font(.system(size: 13)).foregroundStyle(K.muted)
                    Text(draft.answer(n, question)?.shown.joined(separator: ", ") ?? "Not answered").font(.system(size: 14, weight: .semibold))
                }
                .fixedSize(horizontal: false, vertical: true)
            }
            if dialog.state == .stopped {
                Text("It stopped when it asked, so your answers go to it as a message, and it starts again with them.").font(.system(size: 13)).foregroundStyle(K.muted)
            }
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 12)
    }

    private func footer(_ step: Int) -> some View {
        let last = step == dialog.questions.count
        let answered = last ? reachable(step) : draft.answer(step, dialog.questions[step]) != nil
        return VStack(alignment: .leading, spacing: 8) {
            if let error = draft.error {
                Text(error).font(.system(size: 13)).foregroundStyle(K.bad)
            } else if last, !store.live {
                Text("Submit needs a connection to \(dialog.machine).").font(.system(size: 13)).foregroundStyle(K.muted)
            }
            HStack(spacing: 8) {
                if step > 0 { PrimaryButton(title: "Back") { go(step - 1) }.accessibilityIdentifier("dialog-back") }
                PrimaryButton(title: last ? "Submit" : "Next", primary: true, off: !answered || (last && !store.live)) {
                    if last { store.answer(dialog) } else { go(step + 1) }
                }
                .accessibilityIdentifier(last ? "dialog-submit" : "dialog-next")
            }
        }
        .padding(12)
    }
}
