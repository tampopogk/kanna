import XCTest

final class FlowTests: XCTestCase {
    private var app: XCUIApplication!

    override func setUp() {
        continueAfterFailure = false
        app = XCUIApplication()
    }

    private func shot(_ name: String) {
        let a = XCTAttachment(screenshot: app.screenshot())
        a.name = name
        a.lifetime = .keepAlways
        add(a)
    }

    private func see(_ text: String, _ wait: TimeInterval = 15) {
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", text)).firstMatch.waitForExistence(timeout: wait), "missing: \(text)")
    }

    private func tap(_ text: String) {
        let b = app.buttons.containing(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
        XCTAssertTrue(b.waitForExistence(timeout: 15), "missing button: \(text)")
        b.tap()
    }

    private func say(_ text: String) {
        let field = app.textFields["composer"].exists ? app.textFields["composer"] : app.textViews["composer"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText(text)
        shot("typing")
        app.buttons["send"].tap()
    }

    private func tabBar(_ name: String) {
        app.tabBars.buttons[name].tap()
    }

    private func shelf() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna"]
        app.launch()
        tabBar("Shelf")
    }

    private func asks(_ text: String) {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna"]
        app.launch()
        say(text)
        see("Which approach should the app take?")
    }

    func testAPlannersQuestionsAreAnsweredFromThePhone() {
        asks("plan the app")
        see("Asked in its terminal")
        see("SwiftUI on the phone")
        XCTAssertFalse(app.buttons["dialog-next"].isEnabled)
        shot("dialog")
        say("What about pricing?")
        see("Waits until the question is answered")
        shot("dialog-message")
        tap("Web")
        see("How do people sign in?")
        tap("Passkeys")
        see("Choose any")
        tap("Trials")
        tap("Invoices")
        tap("Something else")
        let words = app.textFields["own-words"]
        XCTAssertTrue(words.waitForExistence(timeout: 5))
        XCTAssertTrue(app.keyboards.firstMatch.waitForExistence(timeout: 5), "Something else opens the keyboard on its field")
        words.typeText("Gift cards, too")
        shot("dialog-several")
        app.buttons["dialog-next"].tap()
        see("Who is it for first?")
        app.buttons["dialog-back"].tap()
        see("Choose any")
        app.buttons["dialog-next"].tap()
        tap("Teachers")
        see("Review your answers")
        see("Trials, Invoices, Gift cards, too")
        shot("dialog-review")
        app.buttons["dialog-submit"].tap()
        see("Answering in its terminal")
        see("You answered on the phone")
        XCTAssertFalse(app.staticTexts["Waits until the question is answered"].exists)
        see("I'll write the tasks")
        shot("dialog-answered")
    }

    func testAQuestionAnsweredAtTheMacSaysSo() {
        asks("plan the app, answered at the Mac")
        see("Answered at the Mac")
        XCTAssertFalse(app.buttons["dialog-next"].exists)
        shot("dialog-mac")
    }

    func testAQuestionTouchedAtTheMacCantBeSubmitted() {
        asks("plan the app, touched")
        see("Someone has started answering this")
        XCTAssertFalse(app.buttons["dialog-next"].exists)
        shot("dialog-touched")
    }

    func testAnswersTheTerminalDidntTakeSaySo() {
        asks("plan the app, no luck")
        tap("Native")
        tap("Apple")
        tap("Coupons")
        app.buttons["dialog-next"].tap()
        tap("Students")
        app.buttons["dialog-submit"].tap()
        see("Couldn't answer from here")
        shot("dialog-failed")
    }

    func testATaskThatStoppedWhenItAskedIsAnsweredOnItsPage() {
        shelf()
        tap("Review build output")
        say("ask me first")
        see("It asks in its terminal")
        tap("Native")
        see("It stopped when it asked")
        shot("dialog-task")
        app.buttons["dialog-submit"].tap()
        see("You answered on the phone")
        see("Working")
    }

    func testShelfListsTheRepoSTasks() {
        shelf()
        see("Desk")
        see("3 of 3")
        see("Review build output")
        see("needs you · 40m · mbp")
        see("working · 12m · dev-1")
        app.swipeUp()
        see("blocked by Restore task tabs")
        see("not started")
        see("5 done lately")
        shot("shelf")
    }

    func testAQueuedTaskShowsInTheMergeQueueWithItsStageAndPlace() {
        shelf()
        app.swipeUp()
        see("Merging")
        see("testing · 1st in line")
        see("queued · 2nd in line, after Stats in local time")
        see("merge failed · test failed: quiz_rounds")
        shot("merging")
        tap("Stats in local time")
        see("In the merge queue · 1st in line")
        XCTAssertFalse(app.buttons["pick"].exists, "a queued task can't be picked")
        app.navigationBars.buttons.firstMatch.tap()
        app.swipeUp()
        tap("done lately")
        see("landed")
        shot("landed")
    }

    private func find(_ task: String) {
        let field = app.textFields["Find a task"]
        XCTAssertTrue(field.waitForExistence(timeout: 5))
        field.tap()
        field.typeText(task)
        tap(task)
    }

    func testPickThroughAFullDesk() {
        shelf()
        find("Native diff viewer")
        app.buttons["pick"].tap()
        see("The Desk is full")
        XCTAssertFalse(app.staticTexts["Which Desk?"].exists)
        see("Keep terminal output")
        see("Review build output")
        shot("full")
        tap("Restore task tabs")
        see("On the Desk", 8)
        see("Working")
        shot("picked")
    }

    func testAnAwayTaskKeepsItsRowAndAPickOfItWaitsForItsMachine() {
        shelf()
        find("Document reconnect behavior")
        see("tests-1 is away")
        see("It starts when tests-1 is back")
        shot("away")
        app.buttons["pick"].tap()
        see("The Desk is full")
        tap("Restore task tabs")
        see("On the Desk · starts when tests-1 is back", 8)
        see("Stopped")
        shot("away-picked")
        app.navigationBars.buttons.firstMatch.tap()
        see("stopped · starts when tests-1 is back")
    }

    func testPickShowsOnlyForShelfTasks() {
        shelf()
        tap("Keep terminal output")
        see("On the Desk")
        XCTAssertFalse(app.buttons["pick"].exists)
        see("Merged, and the test passes")
    }

    func testAnsweringATaskStartsIt() {
        shelf()
        tap("Review build output")
        see("It said,")
        say("Drop them and restyle the crash page")
        see("Got it. Carrying on", 12)
        see("Working")
        XCTAssertTrue(app.descendants(matching: .any)["last-words"].exists, "sending hides nothing")
        shot("answered-task")
    }

    func testATaskAnswersThePhoneWithCodeAndChoices() {
        shelf()
        tap("Review build output")
        see("It said,")
        say("Where is it, show me")
        see("Which do I keep?", 12)
        see("build_view.swift")
        tap("The new one")
        see("You chose")
        XCTAssertFalse(app.staticTexts["Both"].exists)
        shot("task-answers")
    }

    func testEveryReplyStaysInTheThread() {
        shelf()
        tap("Review build output")
        let said = app.descendants(matching: .any).matching(identifier: "last-words")
        func replies(_ count: Int) -> Bool {
            XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: NSPredicate(format: "count == %d", count), object: said)], timeout: 12) == .completed
        }
        see("It said,")
        XCTAssertTrue(replies(1))
        say("First")
        XCTAssertTrue(replies(2))
        say("Second")
        XCTAssertTrue(replies(3), "a reply replaces none before it")
    }

    func testAMessageToATaskThatHasnTStartedGoesWithItsFirstMessage() {
        shelf()
        app.swipeUp()
        tap("Schedule history page")
        say("Add an export too")
        see("Waits until it starts")
        see("First message")
        see("A page with every schedule's firings")
        shot("waits")
        app.buttons["pick"].tap()
        tap("Restore task tabs")
        see("Read", 8)
        see("Working")
    }

    private func quiz(_ more: [String] = []) {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna"] + more
        app.launch()
        tabBar("Quiz")
        see("What you know")
    }

    private func play(rightOnce first: Bool = true) {
        XCTAssertTrue(app.buttons["next-round"].waitForExistence(timeout: 8))
        app.buttons["next-round"].tap()
        see("1 of 5")
        shot("drawing")
        app.buttons["drawing-1"].tap()
        see("Right.")
        app.buttons["next-question"].tap()
        tap("With `--no-daemon`".replacingOccurrences(of: "`", with: ""))
        app.buttons["next-question"].tap()
    }

    func testQuizRoundWithAMiss() {
        quiz(["-slowWriter", "YES"])
        shot("map")
        play()
        tap("In the kanna CLI")
        see("Not quite.")
        shot("miss")
        XCTAssertTrue(app.buttons["code-card"].waitForExistence(timeout: 3))
        app.buttons["code-card"].tap()
        see("at ad2317c")
        shot("code-from-quiz")
        app.buttons["close-code"].tap()
        app.buttons["next-question"].tap()
        tap("The app")
        app.buttons["next-question"].tap()
        tap("526")
        app.buttons["next-question"].tap()
        see("4 of 5")
        XCTAssertFalse(app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "days")).firstMatch.exists, "no streak")
        see("The map moved")
        see("72% →")
        shot("end")
        app.buttons["round-done"].tap()
        see("Writing your next round")
        shot("writing")
    }

    func testQuizMeLandsInChat() {
        quiz()
        tap("41 commits")
        app.buttons["quiz-me"].tap()
        see("Writing it now")
        shot("quiz-me")
        see("Round ready: Machines", 10)
        tabBar("Chat")
        XCTAssertTrue(app.buttons["round-card"].waitForExistence(timeout: 5))
        shot("card")
        app.buttons["round-card"].tap()
        see("1 of 5")
    }

    func testARoundResumesAndAMissComesBack() {
        quiz()
        XCTAssertTrue(app.buttons["next-round"].waitForExistence(timeout: 8))
        app.buttons["next-round"].tap()
        app.buttons["drawing-1"].tap()
        app.buttons["next-question"].tap()
        app.buttons["close-round"].tap()
        tap("Back to your round")
        see("2 of 5")
        tap("With --no-daemon")
        app.buttons["next-question"].tap()
        tap("In the kanna CLI")
        app.buttons["next-question"].tap()
        tap("The app")
        app.buttons["next-question"].tap()
        tap("526")
        app.buttons["next-question"].tap()
        see("4 of 5")
        app.buttons["round-done"].tap()
        XCTAssertTrue(app.buttons["next-round"].waitForExistence(timeout: 8))
        see("1 miss back")
        app.buttons["next-round"].tap()
        see("A miss, back again")
        shot("miss-back")
    }

    func testARoundStaysWithItsProject() {
        quiz()
        XCTAssertTrue(app.buttons["next-round"].waitForExistence(timeout: 8))
        app.buttons["next-round"].tap()
        app.buttons["drawing-1"].tap()
        app.buttons["next-question"].tap()
        app.buttons["close-round"].tap()
        XCTAssertTrue(app.buttons.containing(NSPredicate(format: "label CONTAINS %@", "Back to your round")).firstMatch.waitForExistence(timeout: 5))
        app.buttons["repo-switcher"].tap()
        tap("kmux")
        see("Writing your next round")
        XCTAssertFalse(app.buttons.containing(NSPredicate(format: "label CONTAINS %@", "Back to your round")).firstMatch.exists)
        shot("other-project")
        app.buttons["repo-switcher"].tap()
        tap("kanna")
        tap("Back to your round")
        see("2 of 5")
    }

    func testARoundPlaysOfflineAndItsAnswersSyncLater() {
        quiz(["-slowWriter", "YES"])
        XCTAssertTrue(app.buttons["next-round"].waitForExistence(timeout: 8))
        app.buttons["chip"].tap()
        app.buttons["fixture-link"].tap()
        see("A round already on the phone still plays")
        shot("offline")
        play()
        tap("In the daemon")
        app.buttons["next-question"].tap()
        tap("The app")
        app.buttons["next-question"].tap()
        tap("526")
        app.buttons["next-question"].tap()
        see("5 of 5")
        see("These answers sync when studio is back")
        XCTAssertFalse(app.staticTexts["The map moved"].exists)
        shot("offline-end")
        app.buttons["round-done"].tap()
        see("Writing your next round")
        see("72%")
        app.buttons["chip"].tap()
        app.buttons["fixture-link"].tap()
        see("80%", 10)
    }

    func testAnEmptyStoreStartsTheWriterAndAFailureSaysSo() {
        quiz(["-emptyQuiz", "YES", "-writerFails", "YES"])
        see("Writing your next round")
        see("Couldn't write your next round", 12)
        shot("writer-failed")
        app.buttons["try-writing"].tap()
        see("Writing your next round")
    }

    private func chip(_ link: String, more: [String] = []) {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna", "-link", link] + more
        app.launch()
    }

    func testTheChipSaysEachPath() {
        chip("lan")
        see("Direct · LAN")
        app.terminate()
        chip("net")
        see("Direct · internet")
        shot("direct-internet")
        app.buttons["chip"].tap()
        see("A direct path across the internet")
        see("41 ms")
        app.terminate()
        chip("relay")
        see("Relayed")
        app.buttons["chip"].tap()
        see("Through your relay")
        see("Trying")
        shot("relayed")
    }

    func testTheChipMovesWhenAHolePunchWorks() {
        chip("relay,net")
        see("Relayed")
        see("Direct · internet", 12)
    }

    private func neverOffline() {
        XCTAssertFalse(app.staticTexts["Offline"].exists, "said Offline while connecting")
        XCTAssertFalse(app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "Can't reach")).firstMatch.exists, "said it can't reach it while connecting")
    }

    private func talkThenDrop() {
        see("Planner · idle", 10)
        say("Did the e2e pass?")
        see("Schedule history page is out of date", 10)
        app.staticTexts["Did the e2e pass?"].tap()
        app.buttons["chip"].tap()
        app.buttons["fixture-link"].tap()
    }

    func testAMachineSlowToAnswerSaysConnectingNotOffline() {
        chip("lan", more: ["-slowAnswer", "YES"])
        tabBar("Machines")
        see("Have kanna")
        tabBar("Chat")
        talkThenDrop()
        see("Offline", 10)
        app.buttons["chip"].tap()
        app.buttons["fixture-link"].tap()
        app.buttons["chip"].tap()
        see("Connecting…", 5)
        neverOffline()
        see("Connecting to studio", 5)
        see("Schedule history page is out of date")
        neverOffline()
        say("Typed while connecting")
        see("Sends once connected", 3)
        app.staticTexts["Did the e2e pass?"].tap()
        shot("connecting")
        app.buttons["chip"].tap()
        see("Reaching it again")
        shot("connecting-pop")
        app.buttons["chip"].tap()
        tabBar("Machines")
        if !app.staticTexts["Have kanna"].waitForExistence(timeout: 2) { tabBar("Machines") }
        see("Have kanna", 3)
        see("Connecting to studio")
        shot("connecting-machines")
        tabBar("Chat")
        see("Direct · LAN", 20)
        neverOffline()
        XCTAssertTrue(app.staticTexts["Sends once connected"].waitForNonExistence(timeout: 5))
    }

    func testAMachineThatIsGoneSaysOfflineOnceTheDialFails() {
        chip("lan", more: ["-slowDial", "YES"])
        talkThenDrop()
        see("Connecting…", 3)
        neverOffline()
        see("Offline", 10)
        see("Can't reach studio")
        see("Planner · last seen")
        XCTAssertFalse(app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", "never")).firstMatch.exists, "offline doesn't say when it was last seen")
        see("Schedule history page is out of date")
        shot("gone")
    }

    func testTheChipTellsNoNetworkFromAMachineAsleep() {
        chip("lan", more: ["-noNetwork", "YES"])
        see("Offline")
        app.buttons["chip"].tap()
        see("This phone has no network")
        shot("no-network")
    }

    func testTheDemoRunsOnSampleDataAndEnds() {
        app.launch()
        tap("Try the demo")
        shot("after-demo-tap")
        see("Demo")
        tabBar("Shelf")
        see("Demo")
        app.buttons["chip"].tap()
        see("no machine is connected")
        shot("demo")
        app.buttons["end-demo"].tap()
        XCTAssertTrue(app.buttons["scan"].waitForExistence(timeout: 15), "missing: the first screen's pairing button")
        XCTAssertTrue(app.buttons["demo"].exists, "missing: the first screen's demo button")
        XCTAssertFalse(app.buttons["chip"].exists)
    }

    func testAPhoneTooOldForItsMacSaysToUpdate() {
        chip("lan", more: ["-outdated", "YES"])
        see("Kanna versions don't match")
        see("update this phone's app")
        app.buttons["chip"].tap()
        see("speaks phone stream 3")
        shot("outdated")
    }

    func testAMacTooOldForItsPhoneSaysToUpdate() {
        chip("lan", more: ["-olderMac", "YES"])
        see("Kanna versions don't match")
        see("update Kanna on studio")
        shot("older-mac")
    }

    func testADayOldMessageAsksBeforeItGoes() {
        chip("lan", more: ["-dayOld", "kanna"])
        see("A day old, not sent")
        shot("day-old")
        tap("Keep waiting")
        XCTAssertTrue(app.staticTexts["A day old, not sent"].waitForNonExistence(timeout: 10))
        see("Written yesterday")
        app.terminate()
        chip("lan", more: ["-dayOld", "kanna"])
        see("A day old, not sent")
        tap("Discard")
        XCTAssertTrue(app.staticTexts["Written yesterday"].waitForNonExistence(timeout: 10))
    }

    func testADayOldTaskMessageAsksBeforeItGoes() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna", "-dayOld", "kanna", "-dayOldTask", "Review build output"]
        app.launch()
        tabBar("Shelf")
        tap("Review build output")
        see("A day old, not sent")
        tap("Discard")
        XCTAssertTrue(app.staticTexts["Written yesterday"].waitForNonExistence(timeout: 10))
    }

    private func stats() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna"]
        app.launch()
        tabBar("Stats")
    }

    private func machines() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna"]
        app.launch()
        tabBar("Machines")
    }

    func testStatsDrawsTheReply() {
        stats()
        see("72.4%")
        see("of 85 answers")
        see("3h 33m")
        see("Tasks landed")
        app.swipeUp()
        see("Worst functions")
        see("CC 52")
        see("a chart this phone can't draw")
        see("Nothing here yet.")
        shot("stats")
    }

    func testStatsSaysWhatItIsDoingAndKeepsTheOldNumbers() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna", "-statsSteps", "YES"]
        app.launch()
        tabBar("Stats")
        see("Updating: measuring code, 3 of 14 commits")
        see("72.4%")
        shot("stats-updating")
        see("Updating: running coverage")
        see("72.4%")
        XCTAssertTrue(app.staticTexts["Updating: running coverage"].waitForNonExistence(timeout: 10))
        see("72.4%")
    }

    func testStatsScrub() {
        stats()
        let start = app.staticTexts["72.4%"].firstMatch
        XCTAssertTrue(start.waitForExistence(timeout: 5))
        let from = start.coordinate(withNormalizedOffset: CGVector(dx: 1, dy: 4))
        let to = start.coordinate(withNormalizedOffset: CGVector(dx: 4, dy: 4))
        let held = expectation(description: "shot while pressed")
        var image: XCUIScreenshot?
        DispatchQueue.global().asyncAfter(deadline: .now() + 3) {
            image = XCUIScreen.main.screenshot()
            held.fulfill()
        }
        from.press(forDuration: 0.5, thenDragTo: to, withVelocity: .slow, thenHoldForDuration: 4)
        wait(for: [held], timeout: 10)
        let a = XCTAttachment(screenshot: image!)
        a.name = "scrub-held"
        a.lifetime = .keepAlways
        add(a)
    }

    func testStatsStillScrolls() {
        stats()
        let last = app.staticTexts["Erosion"]
        XCTAssertTrue(app.staticTexts["72.4%"].waitForExistence(timeout: 5))
        let before = last.frame.maxY
        app.swipeUp()
        app.swipeUp()
        XCTAssertLessThan(last.frame.maxY, before - 200)
        shot("scrolled")
    }

    func testMachinesListTheRepoSMachines() {
        machines()
        see("Have kanna")
        see("studio")
        see("Planner")
        see("2 on the Desk")
        see("dev-1")
        see("Relayed")
        see("tests-1")
        see("last seen")
        see("1 machine without kanna")
        shot("machines")
        tap("1 machine without kanna")
        see("pi")
    }

    func testAMachineSPageShowsWhatSOnIt() {
        machines()
        tap("mbp")
        see("Mac · aarch64 · 12 cores · Kanna 4.2.0")
        see("Path from studio")
        see("Round trip")
        see("Restore task tabs")
        shot("machine")
    }

    func testRunThePlannerHere() {
        machines()
        tap("dev-1")
        tap("Run the planner here")
        tabBar("Chat")
        see("so one is starting on dev-1", 8)
        XCTAssertTrue(app.staticTexts["Relayed"].waitForExistence(timeout: 5))
        shot("moved")
    }

    func testMovePlannerFromItsOwnPage() {
        machines()
        tap("studio")
        tap("Run the planner on another machine")
        see("It won't know this conversation")
        tap("mbp")
        tabBar("Chat")
        see("so one is starting on mbp", 8)
    }

    func testAnEarlierChatStaysAfterAMove() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna"]
        app.launch()
        say("What's on the Shelf?")
        see("Schedule history page is out of date", 8)
        app.staticTexts["What's on the Shelf?"].tap()
        tabBar("Machines")
        tap("mbp")
        tap("Run the planner here")
        tabBar("Chat")
        see("The planner is on mbp now", 8)
        see("Schedule history page is out of date")
        XCTAssertFalse(app.buttons["Cut it down"].exists, "a question for the old planner can't be answered")
        say("And now?")
        see("Schedule history page is out of date", 8)
        shot("two-planners")
    }

    func testTappingTheChatTabShowsTheLatestMessage() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna", "-longChat", "YES"]
        app.launch()
        let last = app.staticTexts["Earlier note 40 of 40."]
        XCTAssertTrue(last.waitForExistence(timeout: 15))
        XCTAssertTrue(last.isHittable, "the chat opens at the latest message")
        for _ in 0..<4 { app.swipeDown() }
        XCTAssertTrue(app.staticTexts["Earlier note 1 of 40."].waitForExistence(timeout: 5))
        XCTAssertFalse(last.exists && last.isHittable)
        tabBar("Chat")
        XCTAssertTrue(last.waitForExistence(timeout: 5))
        let shown = NSPredicate(format: "isHittable == true")
        wait(for: [expectation(for: shown, evaluatedWith: last)], timeout: 5)
        shot("chat-tab-to-latest")
        for _ in 0..<4 { app.swipeDown() }
        tabBar("Shelf")
        tabBar("Chat")
        wait(for: [expectation(for: shown, evaluatedWith: app.staticTexts["Earlier note 40 of 40."])], timeout: 5)
        tabBar("Shelf")
        tap("Keep terminal output")
        see("On the Desk")
        tabBar("Shelf")
        see("3 of 3")
    }

    func testTheRepoSwitcherMovesTheLink() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna"]
        app.launch()
        app.buttons["repo-switcher"].tap()
        tap("kmux")
        XCTAssertTrue(app.staticTexts["Relayed"].waitForExistence(timeout: 8))
        tabBar("Machines")
        see("Have kmux")
        see("dev-1")
        app.buttons["repo-switcher"].tap()
        tap("kanna")
        XCTAssertTrue(app.staticTexts["Direct · LAN"].waitForExistence(timeout: 8))
    }

    private func crowd(_ projects: Int) {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna", "-projects", "\(projects)"]
        app.launch()
        XCTAssertTrue(app.staticTexts["Direct · LAN"].waitForExistence(timeout: 8))
        app.buttons["repo-switcher"].tap()
    }

    private func pickerRows() -> [XCUIElement] {
        app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'repo-' AND identifier != 'repo-switcher'")).allElementsBoundByIndex.filter(\.isHittable)
    }

    func testACrowdedPickerShowsRecentThenAll() {
        crowd(20)
        see("Opened on this phone")
        XCTAssertTrue(app.buttons["all-repos"].waitForExistence(timeout: 5))
        see("All 20 projects")
        XCTAssertEqual(pickerRows().count, 4, "the current project and three more")
        XCTAssertTrue(app.buttons["repo-tabo"].exists, "a planner asking you fills Recent before you've opened any")
        XCTAssertTrue(app.buttons["repo-tampopomyoko-stay"].exists, "so does a task that needs you")
        XCTAssertTrue(app.buttons["pair-again"].isHittable)
        see("1 needs you on mbp · 2 working on studio")
        shot("recent-20")

        app.buttons["all-repos"].tap()
        XCTAssertTrue(app.navigationBars["All projects"].waitForExistence(timeout: 5))
        see("kanna · mbp")
        see("kanna · studio")
        shot("all-20")
        let search = app.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 5))
        search.tap()
        search.typeText("kong")
        XCTAssertTrue(app.buttons["repo-kanji-kongbu"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["repo-tabo"].exists)
        shot("search")
        search.typeText("\n")
        XCTAssertTrue(app.buttons["repo-switcher"].staticTexts["kanji-kongbu"].waitForExistence(timeout: 5))

        app.buttons["repo-switcher"].tap()
        XCTAssertTrue(app.buttons["repo-kanji-kongbu"].waitForExistence(timeout: 5))
        let rows = pickerRows()
        XCTAssertEqual(rows.first?.identifier, "repo-kanji-kongbu", "the project opened last comes first")
        XCTAssertEqual(rows.dropFirst().first?.identifier, "repo-kanna")

        app.buttons["all-repos"].tap()
        app.searchFields.firstMatch.tap()
        app.searchFields.firstMatch.typeText("booking\n")
        XCTAssertTrue(app.buttons["chip"].waitForExistence(timeout: 5))
        let name = app.buttons["repo-switcher"].frame
        XCTAssertLessThan(name.maxX, app.buttons["chip"].frame.minX, "a long name stops before the chip")
        XCTAssertTrue(app.tabBars.firstMatch.isHittable)
        shot("long-name")
    }

    func testEightProjectsShowFourRecentAndAll() {
        crowd(8)
        see("All 8 projects")
        XCTAssertEqual(pickerRows().count, 4)
        XCTAssertTrue(app.buttons["pair-again"].isHittable)
        shot("recent-8")
    }

    func testAFewProjectsAreAllInTheSheet() {
        crowd(0)
        see("From your machines")
        XCTAssertTrue(app.buttons["repo-kmux"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["all-repos"].exists)
        XCTAssertEqual(pickerRows().count, 2)
    }

    func testAnAsleepPlannerMachineStillLetsYouMoveIt() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna", "-planner", "away"]
        app.launch()
        XCTAssertTrue(app.staticTexts["Offline"].waitForExistence(timeout: 10))
        tabBar("Machines")
        see("Asking")
        tap("mbp")
        XCTAssertTrue(app.buttons["run-here"].waitForExistence(timeout: 10))
        XCTAssertFalse(app.staticTexts["Offline"].exists)
        tap("Run the planner here")
        XCTAssertTrue(app.staticTexts["Direct · LAN"].waitForExistence(timeout: 10))
        tabBar("Chat")
        see("Planner")
    }

    func testLeavingTheAppWhileItRedialsDoesNotStrandIt() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna", "-slowDial", "YES"]
        app.launch()
        see("Planner · idle", 10)
        app.buttons["chip"].tap()
        app.buttons["fixture-link"].tap()
        XCTAssertTrue(app.staticTexts["Planner · idle"].waitForNonExistence(timeout: 10))
        Thread.sleep(forTimeInterval: 4)
        XCUIDevice.shared.press(.home)
        Thread.sleep(forTimeInterval: 1)
        app.activate()
        Thread.sleep(forTimeInterval: 2)
        if !app.buttons["fixture-link"].exists { app.buttons["chip"].tap() }
        XCTAssertTrue(app.buttons["fixture-link"].waitForExistence(timeout: 5))
        app.buttons["fixture-link"].tap()
        see("Planner · idle", 15)
    }

    func testThePhoneTriesItsPlannerItselfWhenAnotherMachineSaysItIsDown() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-repo", "kanna", "-planner", "away", "-plannerWakes", "YES"]
        app.launch()
        XCTAssertTrue(app.staticTexts["Offline"].waitForExistence(timeout: 10))
        see("Planner · idle", 20)
    }

    func testPairingThenChat() {
        app.launchArguments = ["-fixture", "YES", "-paired", "NO"]
        app.launch()
        app.buttons["scan"].tap()
        see("Point at the code")
        shot("scan")
        see("Confirm on the Mac")
        shot("confirm")
        see("Paired with studio")
        shot("paired")
        tap("kanna")
        see("Planner · idle")
        say("is anything on the shelf out of date")
        see("Planner · working")
        shot("working")
        see("Schedule history page", 12)
        see("Planner · asks you", 12)
        shot("question")
        tap("Cut it down")
        see("You chose")
        shot("answered")
        see("Schedule export", 12)
        see("Planner · idle", 12)
    }

    func testNoPlannerStartsOne() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES"]
        app.launch()
        app.buttons["repo-switcher"].tap()
        tap("kmux")
        see("Planner · not running")
        say("what landed overnight")
        see("Waiting for the planner")
        see("so one is starting on dev-1")
        see("Planner · starting on dev-1")
        shot("starting")
        see("Three merges on main", 30)
        see("Read")
    }

    func testBusyPlannerHoldsAMessage() {
        app.launchArguments = ["-fixture", "YES", "-paired", "YES", "-planner", "busy", "-repo", "kanna"]
        app.launch()
        see("Working on something else")
        say("explain codex")
        see("Waiting for its turn to end")
        shot("queued")
        see("Kanna adds", 25)
        XCTAssertTrue(app.buttons["code-card"].waitForExistence(timeout: 8))
        app.buttons["code-card"].tap()
        see("at 270bf73")
        app.buttons["close-code"].tap()
    }
}
