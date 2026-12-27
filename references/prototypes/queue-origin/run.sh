#!/usr/bin/env bash
set -uo pipefail

lab="$(mktemp -d)"
trap 'rm -rf "$lab"' EXIT
cd "$lab"
export GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t GIT_TERMINAL_PROMPT=0
failed=0

tip() (
  cd "$1"
  git checkout -q --detach
  echo "$2" >"$2"
  git add "$2"
  git commit -qm "$2"
  git rev-parse HEAD
  git checkout -q main
)

push() {
  git -C "$1" push --porcelain "${3:-origin}" "$2:refs/heads/main" 2>&1
  echo "exit $?"
}

expect() {
  local said
  said="$(cat)"
  if grep -qF -- "$2" <<<"$said"; then echo "ok    $1: $2"; else echo "WRONG $1: wanted $2, got:"; echo "$said"; failed=1; fi
}

git init -q --bare -b main origin.git
git clone -q origin.git mbp 2>/dev/null
(cd mbp && git symbolic-ref HEAD refs/heads/main && echo 1 >f && git add f && git commit -qm 1 && git push -q origin main)
git clone -q origin.git studio

a="$(tip mbp a)"
b="$(tip studio b)"
push mbp "$a" | expect "the first machine lands" "exit 0"
push studio "$b" | expect "the second loses the race" "[rejected] (fetch first)"
git -C studio fetch -q
push studio "$b" | expect "and still does once it has fetched" "[rejected] (non-fast-forward)"
push mbp "$a" | expect "a push whose answer was lost, repeated" "[up to date]"

git -C mbp merge -q --ff-only "$a"
c="$(tip mbp c)"
echo yours >mbp/c
push mbp "$c" | expect "a checkout with changes in the way still lands" "exit 0"
git -C mbp merge --ff-only "$c" 2>&1 | expect "its files wait" "would be overwritten"
rm mbp/c
git -C mbp merge --ff-only "$c" 2>&1 | expect "and follow once clean" "Fast-forward"

printf '#!/bin/sh\necho "main is protected" >&2\nexit 1\n' >origin.git/hooks/pre-receive
chmod +x origin.git/hooks/pre-receive
d="$(tip mbp d)"
push mbp "$d" | expect "origin refuses it" "[remote rejected]"
push mbp "$d" https://no-such-host.invalid/x.git | expect "origin can't be reached" "exit 128"

rm origin.git/hooks/pre-receive
git -C mbp merge -q --ff-only "$d"
git -C studio merge -q --ff-only origin/main
git -C studio pull -q --ff-only
e="$(tip studio e)"
push studio "$e" | expect "someone pushes while a landing is owed" "exit 0"
push mbp "$d" | expect "the owed push finds the two mains apart" "[rejected] (fetch first)"
git -C mbp fetch -q
git -C mbp merge -q --no-ff -m "both mains" origin/main
both="$(git -C mbp rev-parse HEAD)"
push mbp "$both" | expect "their merge is taken" "exit 0"
git -C origin.git log --format=%H main | grep -cE "^($d|$e)$" | expect "and origin has both landings" "2"
exit $failed
