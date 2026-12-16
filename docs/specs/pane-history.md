# Pane History

**Status:** built · **Builds on:** [app panes](app-panes.md), [file panes](file-panes.md) · **Related:** [markdown zoom](markdown-zoom.md), [code viewer](code-viewer.md)

A markdown, code or web pane keeps one history of everything it showed, whatever the type. Following a link from a doc to a page shows the page in the same pane (the tab doesn't change), and Back shows the doc again where it was left. The pane changes type in place and keeps its ID, name and place in the layout.

**Why:** a doc's link to a mockup, or a mockup's link to the next one, replaced the tab's content with no way back: web panes opened by `kanna open web` kept no history (kmux's default), and Back was enabled anyway and did nothing.

## 1. What a link does

| From | Link to | Shows |
|---|---|---|
| markdown | another `.md` | the doc, in the same pane |
| markdown | a local `.html`, `.svg`, `.pdf`, image, audio or video | the file as a page, in the same pane |
| markdown | a file with `#L12` | a code tab beside the doc, as before ([call tree](call-tree.md)) |
| markdown | any other file | Finder (this Mac's panes only), as before |
| markdown | `http(s)`, `mailto` | the default browser, as before |
| markdown | `#anchor` | a scroll in the doc; no history |
| web | a local `.md` | the doc, in the same pane |
| web | anything else | the page, in the same pane |

## 2. The history

```mermaid
flowchart LR
    A["spec.md<br/>(md, scrolled)"] -->|link| B["index.html<br/>(web)"]
    B -->|link| C["03-myoko.html<br/>(web)"]
    C -.->|Back| B
    B -.->|Back| A
```

- **Kept by the daemon** on the pane's record: two lists, back and forward, of visits. A visit is a type and where: a markdown file's path, a code file's path and line, a web page's URL.
- **Following a link** puts where the pane was on the back list and clears forward. Back and forward move one visit between the lists and show it, changing the pane's type when the visit's differs.
- **Scroll comes from the app:** it keeps each doc's scroll, text size and page zoom by pane and path, and a doc shown again gets them back once its text arrives.
- **A type change** leaves comments (`markup`) off and drops a markdown pane's `--diff` base, a page's title and a code pane's comment.
- **Dropped** when the daemon restarts: the saved layout keeps what each pane shows, not the lists. An app relaunch keeps the lists, and docs come back at the top, since scroll lives in the app.

## 3. Back and forward

- **Pane menu:** Back (⌃⌘←) and Forward (⌃⌘→), on the focused pane, enabled only when its list has somewhere to go. Each record says so: `back: true`, `forward: true` (left out when empty).
- **Also:** a trackpad swipe on a markdown pane, and the mouse's back and forward buttons on markdown and code panes.
- **Not yet:** a swipe on a web pane, and a back button on it.

## 4. Protocol

- **`navigate {pane, type, path|url, line?}`** follows a link to another type: `type` is `md`, `code` or `web`; a `path` is resolved against the pane's file, and a page's path becomes a `file://` URL. With `back` or `forward` it's refused. Without `type`, `navigate` is kmux's.
- **`kanna open web`** always asks for history; kmux's protocol (and its cases) still opens a web pane without it unless asked. `kanna navigate --back` works on any markdown, code or web pane.
- **Remote panes** work the same: the request goes to the machine's daemon, which keeps that pane's history, and a page there is read through it ([file panes](file-panes.md)).

## 5. With the trackpad fix

The task "Markdown panes stop scrolling with the trackpad" works in `MarkdownScrollView`'s swipe (`NSEvent.trackSwipeEvent`), which this leaves alone. They meet in one place: a swipe back from a doc now may replace the markdown view with a web view (the pane stops and starts with the new type) while the swipe's tracking handler is still alive. That task's probe already covers a pane that navigates mid-gesture; its fix should hold when the view that started the swipe is gone.

## 6. Checked by

`a_link_to_another_type_keeps_the_pane_and_its_history_across_types` (`crates/kanna-daemon/tests/panes.rs`): doc → page → a moved page, back twice to the doc, forward, a code visit, the records' `back` and `forward`. E2e `tab_history_across_types` (`scripts/e2e/panes.sh`): a doc's link to a page and to a picture in the same pane and tab, a page's link to the next page and to a doc, Back and Forward from the Pane menu (disabled with nowhere to go, their shortcuts), the doc back at its scroll, and a page opened by `kanna open web` going back. `machine_remote_files` follows a remote doc's link to a page and back.
