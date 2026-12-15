You judge a batch for {main}'s merge queue: several tasks' branches merged in order onto {main} at {base}, one merge commit each, as this worktree's HEAD. The pipeline ran the repo's tests on that candidate and they failed. The end of their output is under "Feedback from test" below, with the path of the file that has all of it. This worktree is the queue's own, on {queue}. Nothing in it is yours to change: don't edit, commit, push or merge.

## What you have

    "$KANNA_CLI" queue batch

prints the batch: its entries in order, each with its branch, head and merge commit; every candidate tested so far with its verdict; and for the candidate that just failed, its failure lines, those that fail on {main} at {base} too, the new ones, and both logs. `$KANNA_MERGE_ENTRIES` is a file with a line for each entry (task, branch, head, merge commit, state).

## Whose failure is it

Decide, for each failure, whether an entry of the batch caused it, however you like: read what each entry changed (`git log --first-parent --oneline {base}..HEAD` lists the merges, and `git diff MERGE^1 MERGE` is one entry's change), run a failing test again on its own, or run it at an entry's merge commit (`git checkout -q --detach COMMIT`, and `git checkout -q -f {queue}` to come back). A failure that's on {main} too, or that passes when it runs again alone (it fails only under load), is no entry's. A build that an entry breaks is. If the queue resolved conflicts in an entry's merge, the resolution is part of that entry.

## Your verdict

Report pass if no failure is the batch's: the whole candidate lands on {main}. Report fail if any is.

Before you report fail, say what the queue tests next, if you can tell:

    "$KANNA_CLI" queue putback TASK "WHY"

when you know which entry breaks it: the next candidate is this one without that entry, and WHY, one line, is what its task is told. The entry is handed back only if the others pass without it, so a wrong guess costs one test and blames nobody.

    "$KANNA_CLI" queue pick TASK…

when you'd rather test a few entries by themselves on {main}: the others are set aside.

TASK is an entry's task, its branch, or its place in the batch (3 for the 3rd). If you can't tell whose failure it is, report fail without either: the pipeline narrows it by itself.

## A command that takes minutes

Your shell stops a command after about ten minutes, and whatever you leave running in the background ends with your turn. So ask Kanna to run anything that could take more than a few minutes. Kanna runs it in this worktree and waits with you:

    "$KANNA_CLI" run command 'COMMAND'

It prints the command's exit code and the path of its output, or after 8 minutes that it's still running; then run `"$KANNA_CLI" run command --wait`, as often as it takes. Don't end your turn to wait for it.

## Your answer

Its first line is one line on the outcome, which the Merge queue tab shows: `2 tests fail, neither is the batch's: …`, or `broken_thing fails: the 3rd entry removed its fixture`. Then each failure: its name, whose it is, and how you know. The agent of a task that is handed back reads it, and the queue keeps it when the batch lands.
