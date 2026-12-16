# Phone: an Agent's Questions

**Status:** built · **Tested:** e2e `phone_questions`, `phone_questions_task`, `real_agent_questions`, `cargo test -p kanna-detect questions`, `-p kanna-daemon` (the store), `FlowTests` (§8; written and compiling, not run yet) · **Part of:** [Kanna on the phone](mobile-app.md) · **Mockup:** [`references/mockups/phone-questions.html`](../../references/mockups/phone-questions.html) · **Builds on:** [chat](mobile-chat.md), [the Shelf](mobile-shelf.md), [agent status](agent-status.md), [agent messaging](agent-messaging.md)

When an agent waits on its own question dialog (Claude's AskUserQuestion, Codex's `request_user_input`), the phone shows that dialog: each question, its options with their descriptions, a free-text choice, and Submit. Submit types the answers into the agent's terminal, so the dialog closes there as if answered at the Mac. Before this, the phone showed only *needs you*, and a message from the phone waited behind the dialog, so a planner that asked looked stuck until someone reached the Mac.

![Asking: the dialog in the chat, several choices and your own words, Submit, answering, a message while it asks](mobile-questions.png)

```mermaid
sequenceDiagram
    participant A as agent (its terminal)
    participant S as its session file
    participant D as daemon
    participant P as phone
    A->>S: the question tool call
    A-->>D: OSC 7501 blocked: needs you
    D->>S: read the pending call
    D->>D: phone_chat item {kind: dialog, open}, heed the terminal
    D-->>P: chat {item}
    P->>D: chat.answer {seq, answers}
    D->>D: still pending, nobody typed since?
    D->>A: keys: digits, Down, pasted text, Enter
    A->>S: the tool result with the answers
    D->>S: read the result
    D-->>P: item {answered, by: phone, answers}
```

## Contents

1. [Where the questions come from](#1-where-the-questions-come-from)
2. [On the phone](#2-on-the-phone)
3. [Answering in the terminal](#3-answering-in-the-terminal)
4. [Answered elsewhere](#4-answered-elsewhere)
5. [Messages while it asks](#5-messages-while-it-asks)
6. [Permission prompts](#6-permission-prompts)
7. [Wire and store](#7-wire-and-store)
8. [Tests](#8-tests)
9. [Rejected](#9-rejected)
10. [Glossary](#10-glossary)

## 1. Where the questions come from

**From the agent's session file,** the one Kanna already reads for [last words](mobile-shelf.md#last-words). Both agents write the question tool's call there before the dialog shows, and its result once it closes, so one file says what's asked, whether it's still open, and how it ended.

| Agent | Pending dialog | Outcome |
|---|---|---|
| claude | An `AskUserQuestion` `tool_use` with no `tool_result` for its `id` | The result's `toolUseResult.answers` (question → answer, several joined with `, `), or `is_error`: declined |
| codex | A `request_user_input` `function_call` with no `function_call_output` for its `call_id` | The output's `answers` (question id → list; a note as `user_note: TEXT`) |

- **Read when** the agent reports it waits on a question: its [OSC 7501 report](agent-status.md#3-the-report-osc-7501) is `blocked` with `kind=question`. Both agents send that kind, and a permission prompt says `kind=permission`, so a prompt is never taken for a question. Read again 2 s later, as for last words. A pending call with an id the thread hasn't seen makes a dialog item.
- **Which file:** a live Claude's own registry entry (`sessions/PID.json`, or its [parked job's](agent-messaging.md#6-a-parked-claude)) names its session and folder, so a planner in the main checkout is never confused with another conversation there. Codex: the session Kanna resumes it with.
- **Codex asks only in Plan mode.** In Default mode, which Kanna starts it in, `request_user_input` is refused before any dialog shows. Its questions take one answer each, and it always adds *None of the above* with a note.
- **Checked against** claude 2.1.335 and 2.1.347 and codex 0.167.0, and kept honest by e2e `real_agent_questions` (§8).

## 2. On the phone

![Outcomes: answered on the phone, answered at the Mac, declined, being answered at the Mac, didn't take, no longer asked](mobile-questions-outcomes.png)

![A task: its card on its page, and one its runner stopped](mobile-questions-task.png)

- **Where:** the planner's in its chat, a task's on its page after its last words, as one card.
- **One question at a time,** with the agent's headers as steps. A single-choice tap moves on; several-choice questions have boxes and Next. *Something else* is the dialog's free-text choice and opens a field. The last step lists every answer with Submit; nothing reaches the Mac before Submit.
- **Status:** the planner reads *Asks you* and a task *needs you*, as for a `kanna phone ask`. A planner that needs you for anything else still reads *Needs you at studio*.
- **No *Chat about this*:** a message does that job, and goes once the dialog is answered (§5).
- **A Shelf task that asks** [keeps its dialog open](shelf-runners.md#an-agent-that-asks) without taking a runner, so its card works like any other.
- **One Kanna stopped while it asked** (past `shelf.asking`, or `kanna task stop`) has no dialog left to type into. Its card still takes answers: Submit sends them as a message, which starts it again with them. Any other message waits for the question, as at the Mac. Claude then isn't told to ask again, as it is when you start it unanswered. Codex doesn't ask its question again on resume, as it does an approval: it comes back to an empty prompt, *Conversation interrupted* (0.167.0), so the card is the only place its question still stands.
- **Offline:** the card shows as last seen, and Submit is off, as Pick is ([link §5](mobile-link.md#5-offline)): typing into a terminal hours later could answer a different question.

## 3. Answering in the terminal

The daemon on the agent's machine turns the answers into keys and sends them to the agent's terminal, through the same input as `kanna send-key` and `kanna send`, 200 ms apart, since each TUI reads one key per event.

| Step | claude | codex |
|---|---|---|
| A choice, one answer | its digit (moves on) | its digit (moves on; the last one submits) |
| Own words, one answer | the digit after the last option, the text pasted, Enter | Down to *None of the above*, Tab, the text pasted, Enter |
| Several answers | each digit (toggles), Down past the options (pasting own words on the way, which ticks it), Enter on Next | none |
| Submit | `1` on the review, unless it was one single-answer question | none |

- **A lone question with several answers** has the review in claude 2.1.335 but not in 2.1.347, where Enter records it. Kanna waits 1 s before that last `1` and sends it only if the dialog is still open, so it's right for both.
- **Only an untouched dialog.** Keys from the phone are relative to where the dialog is, so they're sent only if nobody typed in that terminal since the dialog item was made. The daemon [heeds](run-tab.md) (the wire reports input to it) the terminal when it makes the item, and the first typing at the Mac (focus reports aside) marks the card *being answered at the Mac*: the phone stops offering Submit and says to finish it there. Kanna's own keys don't count.
- **Checked before each key, not only the first:** the same call is still pending in the session, the agent still reports a question, and nobody has typed. Otherwise the rest of the keys stay unsent, so they can't land in whatever came next.
- **Your own words are one line of plain text:** line breaks become spaces, and control characters are dropped, so nothing in them can press a key or end the paste.
- **Checked after:** the session's outcome within 10 s. Answers that match are *answered on the phone*; others are *answered at the Mac* with what it recorded; none is *couldn't answer from here*, and the daemon logs the keys it sent.
- **The Mac's terminal** shows what the agent shows for any answer: the dialog closes and its own summary of the answers stays in the scrollback.
- **Once:** `chat.answer` carries the phone's UUID; a repeat gets the item as it is.

## 4. Answered elsewhere

- **At the Mac first:** when the pane leaves needs you, or the next read finds the outcome, the card folds to *Answered at the Mac* with the answers, or *Declined at the Mac*. A Submit after that is refused (`answered`) and changes nothing.
- **Gone unanswered:** the agent exited or the turn was interrupted with no result: the card folds to *No longer asked*.
- **The daemon restarted meanwhile:** 5 s after it starts it reads the session of every unsettled dialog and settles it or watches it again. One it was typing into becomes *couldn't answer from here*, as where its keys stopped isn't known.
- **The phone was away:** it reads its chat again from the oldest unsettled dialog, not only from its last item.
- **A task's card** is on the machine that runs it, and its page reads it through the planner machine like the rest ([Shelf §1](mobile-shelf.md#1-the-list-and-a-task)).

## 5. Messages while it asks

A message to an agent that's asking still waits ([delivery](agent-messaging.md#2-delivery)): Claude can't read one until the dialog closes, and a message is never typed as an answer. The phone now says so.

- **The message's state** is *Waits until the question is answered* while its recipient has an open dialog item, in the chat and on a task's page, then *Read* once delivered.
- **`task.send`'s reply** says `state: "question"` in that case.

## 6. Permission prompts

Not in this, and they should follow as their own task, on the same three parts: the pending call in the session file (the command or edit to approve), the heed guard, and keys. They're apart because approving is a different act from answering: the phone shows a command it can only summarise, Claude's *don't ask again* writes a rule into settings, and the options differ per tool and per version. That task offers only *Yes* and *No*, never a standing rule. It matters less than questions for you: a user who answered yes to *skip permission prompts?* (`agents.prompts: skip`, [new Desk §2](new-desk.md#2-its-planning-terminal)) never sees one.

## 7. Wire and store

- **A `dialog` item** in `phone_chat`, in the planner's thread or the task's. Its `doc`: `agent`, `call` (the tool call's id), `pane`, `questions` (`header`, `question`, `multi`, `options` with `label` and `description`), `state` (`open`, `touched`, `sending`, `answered`, `declined`, `gone`, `failed`, `stopped`), `file` (the session), `by` (`phone`, `mac`), `answers` (per question, a list of strings).
- **Requests:** `chat.answer {repo, id, seq, answers}`, `task.answer {task, id, seq, answers}` (sent on to the task's machine as `here.answer`). `answers` holds one `{choices: [LABEL…], text}` per question. Refusals: `answered`, `touched`, `gone`, `bad_request`.
- **Notices:** `chat {repo, item}` for the planner's; `tasks {repo}` for a task's, as any change to its page.
- **Code:** `kanna_detect::questions` reads dialogs and outcomes and plans the keys; `crates/kanna-daemon/src/questions.rs` makes the items, heeds and answers; the phone app's `DialogCard`.

## 8. Tests

- **`cargo test -p kanna-detect`:** dialogs and outcomes from both agents' files; the key plans for each step of §3.
- **`cargo test -p kanna-daemon`:** a database from before keeps its phone chat and takes a dialog.
- **e2e `phone_questions`** (phone area, the mock agent as claude, which writes a session file and draws a dialog that takes the same keys): the planner asks, the phone sees the questions, a phone message says it waits, the phone answers and the mock records it, the message is then delivered. Then one dialog each: answered with `kanna send-key` (*answered at the Mac*, and a late answer refused), declined, typed into over the app link (refused as touched, nothing typed), and closed at the Mac while the phone's keys go in (the rest stay unsent). An approval shows no card.
- **e2e `phone_questions_task`:** the same from a Desk task's page, from a Shelf task's, waiting with its dialog open, and from one stopped past `shelf.asking`, started again by the phone's answers.
- **e2e `real_agent_questions`:** real claude (four questions, a lone one, a lone one with several answers), and codex in Plan mode, against the mock model; the session records exactly the answers sent. Each is then stopped while it asks, and the phone's answers start it again.
- **`FlowTests`:** the card's steps, Submit, and each outcome on the fixture backend.

## 9. Rejected

- **A hook on the question tool:** it runs before the dialog shows, so to answer it would have to block, and the Mac would never see the dialog. What it would carry is in the session file already, and Kanna leaves agents' hook settings alone.
- **Reading the dialog off the screen:** a TUI's screen is chrome, wrapped lines and a cursor, and changes with each version; the session file is the agent's own record.
- **Codex's app-server for answers:** the dialog's request goes to the TUI that started the turn, not to Kanna's connection.
- **Answering a half-answered dialog:** keys can't undo what someone ticked or typed at the Mac.
- **Letting a message through as the answer:** a message is never typed into a prompt ([messaging](agent-messaging.md#2-delivery)).

## 10. Glossary

| Term | Meaning |
|---|---|
| **Question dialog** | An agent's own multiple-choice prompt in its terminal: Claude's AskUserQuestion, Codex's `request_user_input` |
| **Touched** | A dialog someone typed into at the Mac after the phone saw it |
| **Heed** | The daemon's watch on a terminal that tells it when someone types there |
