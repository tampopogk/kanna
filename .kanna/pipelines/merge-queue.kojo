lands   = on jeremys-mac-studio
batch   = 8
merge   = run git merge --no-ff -m "$KANNA_MERGE_MESSAGE" "$KANNA_MERGE_HEAD" each entry label "merging"
resolve = agent prompt merge-resolve verdict each entry label "resolving conflicts"
test    = run scripts/merge-test.sh label "testing"
judge   = agent prompt merge-judge verdict label "judging a failure"
settle  = settle by halves label "narrowing"
merge   -[pass]-> test
merge   -[fail]-> resolve
resolve -[pass]-> test
test    -[pass]-> settle
test    -[fail]-> judge
judge   -> settle
settle  -[fail, max 5]-> merge
settle  -> done
