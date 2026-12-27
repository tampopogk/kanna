#!/bin/sh

has() {
  command -v "$1" >/dev/null 2>&1
}

kanna= zsh= gh=gh repos="$HOME/.kanna-v4/repos" mine="$HOME/.kanna-v4/config.json"
while [ $# -gt 0 ]; do
  case $1 in
    --has)
      has "$2" || exit 4
      [ $# -lt 3 ] || { command -v "$2" && env -0; } >"$3"
      exit ;;
    --kanna) kanna=$2; shift 2 ;;
    --gh) gh=$2; shift 2 ;;
    --zsh) zsh=$2; shift 2 ;;
    --repos) repos=$2; shift 2 ;;
    --config) mine=$2; shift 2 ;;
    --) shift; break ;;
    *) break ;;
  esac
done

shell() {
  trap - INT
  if [ -n "$zsh" ]; then
    case "${SHELL##*/}" in
      zsh) [ -z "${ZDOTDIR+x}" ] || export KANNA_ZSH_ZDOTDIR="$ZDOTDIR"; export ZDOTDIR="$zsh" ;;
    esac
  fi
  exec "${SHELL:-/bin/sh}" -l
}
trap 'echo; shell' INT

say() {
  printf '%s\n' "$*" | tr -d '\000-\010\013-\037\177'
}

tilde() {
  case $1 in
    "$HOME") echo "~" ;;
    "$HOME"/*) echo "~${1#"$HOME"}" ;;
    *) echo "$1" ;;
  esac
}

edit='
bindkey -e
bindkey "^[[1;3D" backward-word
bindkey "^[[1;3C" forward-word
bindkey "^[^[[D" backward-word
bindkey "^[^[[C" forward-word
WORDCHARS=${WORDCHARS//\/}
HISTSIZE=1000
for line in ${(f)3}; do print -s -r -- $line; done
if [[ $2 == folders ]]; then
  folders() {
    local word=$LBUFFER folder=$LBUFFER common f
    [[ $word == "~" ]] && { LBUFFER="~/"; return; }
    [[ $word == "~/"* ]] && folder=$HOME${word#"~"}
    local found=( $folder*(N-/) )
    (( $#found )) || { zle beep; return; }
    [[ $folder == $word ]] || found=( "~"${^found#$HOME} )
    if (( $#found == 1 )); then
      LBUFFER=$found[1]/
      return
    fi
    common=$found[1]
    for f in $found; do
      while [[ $f != $common* ]]; do common=${common%?}; done
    done
    LBUFFER=$common
    zle -M "${(F)found:t}"
  }
  zle -N folders
  bindkey "^I" folders
else
  bindkey "^I" beep
fi
line=
vared -e -h -p ${1//\%/%%} line || exit 1
print -rn -- $line >&3
'
asked=

ask() {
  prompt=$(printf '%s ' "$1" | tr -d '\000-\010\013-\037\177')
  if [ -t 0 ] && [ -x /bin/zsh ]; then
    { answer=$(/bin/zsh -f -c "$edit" zsh "$prompt" "$2" "$asked" 3>&1 1>&4) || { echo; shell; }; } 4>&1
    [ -z "$answer" ] || asked="$asked$answer
"
  else
    printf '%s' "$prompt"
    read -r answer || { echo; shell; }
  fi
}

moved() {
  url=$(pwd -P | sed 's/%/%25/g; s/ /%20/g')
  printf '\033]7;file://localhost%s\033\\' "$url"
}

origin_is() {
  origin=$(git -C "$1" remote get-url origin 2>/dev/null) || return 1
  case ${origin%.git} in
    *"${2%.git}") return 0 ;;
  esac
  return 1
}

place() {
  url=${1%/}
  url=${url%.git}
  name=$2
  case $url in
    file://*|/*|.*|'') echo "local/$name"; return ;;
    *://*) rest=${url#*://}; rest=${rest##*@}; host=${rest%%/*}; path=${rest#*/} ;;
    *:*) rest=${url##*@}; host=${rest%%:*}; path=${rest#*:} ;;
    *) echo "local/$name"; return ;;
  esac
  host=${host%%:*}
  case /$path/ in
    *//*|*/.*) echo "local/$name"; return ;;
  esac
  case $path in
    */*) echo "$path" ;;
    *) echo "$host/$path" ;;
  esac
}

misplaced() {
  common=$(git -C "$1" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)
  case $common in
    */.git) main=$(cd "${common%/.git}" && pwd -P) ;;
    *) main=$(cd "$1" && pwd -P) ;;
  esac
  origin=$(git -C "$main" remote get-url origin 2>/dev/null)
  root=$(cd "$repos" 2>/dev/null && pwd -P) || root=$repos
  want="$root/$(place "$origin" "$(basename "$main")")"
  [ "$main" != "$want" ]
}

project() {
  [ -n "$kanna" ] || return 1
  request=$(jq -nc --arg action "$1" --arg path "$main" '{cmd: "project", args: {action: $action, path: $path}}') || return 1
  "$kanna" raw "$request" 2>/dev/null
}

offer() {
  say "$(tilde "$main") isn't in $(tilde "$repos"), where Kanna keeps its projects so each has the same place on every machine."
  say "Import a copy there: kanna project import $(tilde "$main")"
  [ -n "$kanna" ] || return 1
  choices="Y/n"
  [ "$1" = never ] && choices="Y/n/never"
  ask "Import it into $(tilde "$want") now? [$choices]"
  case $answer in
    [nN][eE][vV][eE][rR])
      [ "$1" = never ] && project never >/dev/null && say "Kanna won't ask again for $(tilde "$main"). Import it any time: kanna project import $(tilde "$main")"
      return 1 ;;
    [nN]*) return 1 ;;
  esac
  back=$(pwd -P)
  cd "$HOME" && moved
  tries=0
  while :; do
    said=$("$kanna" project import "$main" 2>&1) && { say "$said"; cd "$want"; return; }
    case $said in
      *"from a terminal outside it"*) [ "$tries" -lt 20 ] && { tries=$((tries + 1)); sleep 0.2; continue; } ;;
    esac
    say "$said"
    cd "$back" && moved
    return 1
  done
}

go() {
  if [ "$(cd "$1" && pwd -P)" = "$(cd "$HOME" && pwd -P)" ]; then
    cd "$1"
    return
  fi
  if misplaced "$1"; then
    offer
    return
  fi
  cd "$1"
}

clone() {
  how=$1 from=$2 name=$3
  dest="$repos/$(place "$from" "$name")"
  [ "$how" = gh ] && dest="$repos/$from"
  if [ -e "$dest" ]; then
    if origin_is "$dest" "$from"; then
      say "Opened $(tilde "$dest") (already cloned)"
      cd "$dest" && return 0
    fi
    say "$(tilde "$dest") is already there, and isn't a clone of $from."
    return 1
  fi
  if [ "$how" = gh ]; then
    command -v "$gh" >/dev/null 2>&1 || { echo "gh isn't installed: give the repo's URL."; return 1; }
  fi
  mkdir -p "${dest%/*}" || return 1
  say "Cloning $from into $(tilde "$dest")…"
  case $how in
    gh)
      "$gh" repo clone "$from" "$dest" && { cd "$dest"; return; }
      rmdir "${dest%/*}" 2>/dev/null
      case $("$gh" api "repos/$from" --silent 2>&1) in
        *"HTTP 404"*) unmade "$from"; return ;;
      esac ;;
    *) git clone -- "$from" "$dest" && { cd "$dest"; return; } ;;
  esac
  say "Couldn't clone $from."
  return 1
}

lower() {
  printf '%s' "$1" | tr '[:upper:]' '[:lower:]'
}

unmade() {
  owner=${1%%/*} name=${1#*/}
  case $owner/$name in
    .*|*/.*) return 1 ;;
  esac
  login=$("$gh" api user --jq .login 2>/dev/null) || login=
  if [ -n "$login" ] && [ "$(lower "$owner")" = "$(lower "$login")" ]; then
    ask "$1 isn't on GitHub. Start it as a new project? [Y/n]"
  elif [ -n "$login" ] && "$gh" api "user/memberships/orgs/$owner" --silent >/dev/null 2>&1; then
    ask "$1 isn't on GitHub, or it's private and $login can't see it. Start it as a new project? [Y/n]"
  else
    say "$1 isn't a repo ${login:-your gh login} can see: it's private to $owner, or it isn't there, and ${login:-your gh login} can't make repos under $owner."
    return 1
  fi
  case $answer in
    [nN]*) return 1 ;;
  esac
  case $("$gh" config get git_protocol -h github.com 2>/dev/null) in
    ssh) url="git@github.com:$1.git" ;;
    *) url="https://github.com/$1.git" ;;
  esac
  dest="$repos/$1"
  mkdir -p "$dest" && git init -q "$dest" && git -C "$dest" remote add origin "$url" || { say "Couldn't make $(tilde "$dest")."; return 1; }
  say "Made $(tilde "$dest"), meant for github.com/$1 (origin $url, not made on GitHub yet)"
  cd "$dest"
}

where() {
  say "Open a project, clone a repo (a URL or owner/repo), or name a new project. Kanna keeps them in $(tilde "$repos"): a clone or a new GitHub project as OWNER/NAME, another new project as local/NAME."
  echo
  recent= recents=0
  listed=$([ -n "$kanna" ] && "$kanna" projects --json 2>/dev/null)
  count=$(printf '%s' "$listed" | jq -e '.projects | length' 2>/dev/null) || count=0
  question="Folder, repo or name:"
  if [ "$count" -gt 0 ] 2>/dev/null; then
    echo "Recent:"
    while [ "$recents" -lt "$count" ]; do
      project=$(printf '%s' "$listed" | jq -er ".projects[$recents].path // empty" 2>/dev/null) || break
      label=$(printf '%s' "$listed" | jq -er ".projects[$recents].label // empty" 2>/dev/null) || label=$(tilde "$project")
      recents=$((recents + 1))
      recent="$recent$project$nl"
      say "  $recents  $label"
    done
    echo
    question="Folder, repo, name or number [1]:"
  fi
  while :; do
    ask "$question" folders
    if [ "$recents" -gt 0 ]; then
      case $answer in
        '') answer=1 ;;
      esac
      case $answer in
        *[!0-9]*) ;;
        *)
          if [ "$answer" -ge 1 ] && [ "$answer" -le "$recents" ]; then
            folder=$(printf '%s\n' "$recent" | sed -n "${answer}p")
            if [ -d "$folder" ]; then
              go "$folder" && break
            else
              say "No folder $(tilde "$folder")."
            fi
          else
            say "Choose 1 to $recents, or a folder, repo or name."
          fi
          continue ;;
      esac
    fi
    case $answer in
      '') continue ;;
      https://*|http://*|ssh://*|git://*|file://*|git@*)
        name=$(basename "${answer%/}" .git)
        name=${name##*:}
        clone git "$answer" "$name" && break
        continue ;;
    esac
    case $answer in
      '~') folder=$HOME ;;
      '~/'*) folder="$HOME/${answer#'~/'}" ;;
      *) folder=$answer ;;
    esac
    if [ -d "$folder" ]; then
      go "$folder" && break
      continue
    fi
    case $answer in
      '~'*|.*|/*) say "No folder $answer." ;;
      */*)
        case $answer in
          */*/*|*[!A-Za-z0-9._/-]*) say "No folder $answer." ;;
          *) clone gh "$answer" "${answer#*/}" && break ;;
        esac ;;
      *[!A-Za-z0-9._-]*|[!A-Za-z0-9]*) echo "A project's name is letters, digits, '.', '-' and '_'." ;;
      *)
        dest="$repos/local/$answer"
        if [ -d "$dest" ]; then
          say "Opened $(tilde "$dest")"
        else
          mkdir -p "$dest" || continue
          say "Made $(tilde "$dest")"
        fi
        cd "$dest" && break ;;
    esac
  done
  echo
  moved
}

current() {
  [ -f "$1" ] || return 1
  case $(jq -r '.version // empty' "$1" 2>/dev/null) in
    ''|1) ;;
    *) return 1 ;;
  esac
}

setting() {
  key=$1
  shift
  for file in "$@"; do
    current "$file" || continue
    value=$(jq -er --arg key "$key" 'getpath($key | split(".")) // empty' "$file" 2>/dev/null) && [ -n "$value" ] && { echo "$value"; return; }
  done
}

save() {
  file=$1 section=${2%%.*} key=${2#*.}
  dir=$(dirname "$file")
  [ -L "$dir" ] || [ -L "$file" ] && return 1
  mkdir -p "$dir" || return 1
  if [ ! -s "$file" ]; then
    printf '{\n  "version": 1,\n  "%s": {\n    "%s": "%s"\n  }\n}\n' "$section" "$key" "$3" >"$file"
    return
  fi
  current "$file" || return 1
  json=$(jq --arg key "$2" --arg value "$3" 'setpath($key | split("."); $value)' "$file") && printf '%s\n' "$json" >"$file"
}

nl='
'
installed=
while [ $# -ge 4 ]; do
  has "$2" && installed="$installed$1	$3	$4$nl"
  shift 4
done

if [ -n "$kanna" ] && [ -z "$KANNA_PLANNER_AGENT" ]; then
  "$kanna" agents setup --ask
  "$kanna" agents update --ask
fi

if [ -n "$KANNA_PLANNER_AGENT" ]; then
  :
elif [ "$(pwd -P)" = "$(cd "$HOME" && pwd -P)" ]; then
  where
elif misplaced .; then
  if project asked | jq -e '.never == true' >/dev/null 2>&1; then
    say "$(tilde "$main") is outside $(tilde "$repos"), so its tasks don't start. Import it: kanna project import $(tilde "$main")"
  else
    offer never && moved
  fi
  echo
fi

if [ -z "$installed" ]; then
  echo "No agent Kanna knows is installed (claude, codex, opencode or agy). Install one, then start it here."
  shell
fi

count=$(printf '%s' "$installed" | grep -c .)
chosen=
top=$(git rev-parse --show-toplevel 2>/dev/null)
wanted=${KANNA_PLANNER_AGENT:-$(setting planning.agent ${top:+"$top/.kanna/config.json"} "$mine")}
if [ -n "$wanted" ]; then
  chosen=$(printf '%s' "$installed" | awk -F '\t' -v n="$wanted" '$1 == n { print; exit }')
  [ -n "$chosen" ] || say "planning.agent is $wanted, which isn't installed."
fi
if [ -z "$chosen" ] && [ "$count" -eq 1 ]; then
  chosen=$installed
fi
if [ -z "$chosen" ]; then
  echo "Choose an agent for planning and task creation"
  echo
  printf '%s' "$installed" | awk -F '\t' '{ printf "  %d  %s\n", NR, $1 }'
  echo
  while :; do
    ask "Choose [1]:"
    [ -n "$answer" ] || answer=1
    case $answer in
      *[!0-9]*) ;;
      *) [ "$answer" -ge 1 ] && [ "$answer" -le "$count" ] && break ;;
    esac
    say "Choose 1 to $count."
  done
  chosen=$(printf '%s' "$installed" | sed -n "${answer}p")
  name=${chosen%%	*}
  if [ -n "$top" ]; then
    if save "$top/.kanna/config.json" planning.agent "$name"; then
      say "$name plans $(basename "$top") from now on (planning.agent in .kanna/config.json)."
    else
      say "Couldn't write $top/.kanna/config.json."
    fi
  fi
  echo
fi

prompts=$(setting agents.prompts "$mine")
if [ -n "$KANNA_PLANNER_AGENT" ] && [ "$prompts" != skip ]; then
  prompts=ask
fi
case $prompts in
  ask|skip) ;;
  *)
    ask "Let Kanna's agents work without permission prompts? They'll run commands and edit files without asking. [y/N]"
    case $answer in
      [yY]*) prompts=skip how="work without permission prompts" ;;
      *) prompts=ask how="ask permission" ;;
    esac
    if save "$mine" agents.prompts "$prompts"; then
      say "Kanna's agents $how from now on (agents.prompts in $(tilde "$mine"))."
    else
      say "Couldn't write $(tilde "$mine")."
    fi
    echo ;;
esac

planner() {
  [ -n "$kanna" ] && [ -n "$KANNA_TERMINAL" ] || return 1
  group=$(ps -o pgid= -p $$ 2>/dev/null | tr -d ' ')
  request=$(jq -nc --arg pane "$KANNA_TERMINAL" --arg folder "$(pwd -P)" --arg agent "$1" --arg step "$2" --arg group "$group" '{cmd: "tasks", args: {action: "planner", step: $step, pane: $pane, folder: $folder, agent: $agent, group: $group}}') || return 1
  "$kanna" raw "$request" 2>/dev/null
}

elsewhere() {
  request=$(jq -nc --arg action "$1" --arg repo "$(pwd -P)" --argjson n "${2:-0}" '{cmd: "planner", args: {action: $action, repo: $repo, n: $n}}') || return 1
  "$kanna" raw "$request" 2>&1
}

away() {
  shown=
  while :; do
    page=$(elsewhere page) || page=
    state=$(printf '%s' "$page" | jq -r '.state // empty' 2>/dev/null)
    text=$(printf '%s' "$page" | jq -r '.text // empty' 2>/dev/null)
    case $state in
      here) return ;;
      gone) break ;;
    esac
    [ -z "$text" ] || [ "$text" = "$shown" ] || { echo; say "$text"; }
    [ -z "$text" ] || shown=$text
    sleep 1
  done
  echo
  say "$text"
  echo
  say "  1  Bring it back here"
  say "  2  Start a new planner here"
  kept=$(printf '%s' "$page" | jq -r '.aside | length' 2>/dev/null) || kept=0
  printf '%s' "$page" | jq -r '.aside | to_entries[] | "  \(.key + 3)  Resume \(.value)"' 2>/dev/null | tr -d '\000-\010\013-\037\177'
  echo
  while :; do
    ask "Choose:"
    case $answer in
      1)
        said=$("$kanna" planner move --back 2>&1) && { say "$said"; echo; back; return; }
        say "$said" ;;
      2)
        said=$(elsewhere new) && return
        say "$said" ;;
      ''|*[!0-9]*) say "Choose 1 to $((kept + 2))." ;;
      *)
        if [ "$answer" -ge 3 ] && [ "$answer" -le "$((kept + 2))" ]; then
          said=$(elsewhere resume "$((answer - 2))") && return
          say "$said"
        else
          say "Choose 1 to $((kept + 2))."
        fi ;;
    esac
  done
}

back() {
  while :; do
    case $(elsewhere page | jq -r '.state // empty' 2>/dev/null) in
      here) return ;;
    esac
    sleep 1
  done
}

both=${chosen#*	}
both=${both%"$nl"}
name=${chosen%%	*}
while :; do
  case $prompts in
    skip) command=${both#*	} ;;
    *) command=${both%%	*} ;;
  esac
  reply=$(planner "$name" start)
  if printf '%s' "$reply" | jq -e '.page == true' >/dev/null 2>&1; then
    trap 'echo; shell' INT
    away
    sleep 1
    continue
  fi
  given=$(printf '%s' "$reply" | jq -er '.command // empty' 2>/dev/null) && command=$given
  runs=$(printf '%s' "$reply" | jq -er '.agent // empty' 2>/dev/null) || runs=$name
  said=$(printf '%s' "$reply" | jq -r '.said // empty' 2>/dev/null)
  [ -z "$said" ] || { say "$said"; echo; }
  after=$(printf '%s' "$reply" | jq -er '.after // empty' 2>/dev/null) && {
    waited=0
    while [ "$waited" -lt 50 ] && kill -0 -- "-$after" 2>/dev/null; do
      [ "$waited" -eq 5 ] && echo "Waiting for the last planner to end…"
      sleep 0.2
      waited=$((waited + 1))
    done
  }
  trap : INT
  eval "$command"
  echo
  reply=$(planner "$runs" quit)
  printf '%s' "$reply" | jq -e '.page == true' >/dev/null 2>&1 || break
done
again=$(printf '%s' "$reply" | jq -er '.again // empty' 2>/dev/null) && command=$again
say "The planning agent quit. Start it again: $command"
shell
