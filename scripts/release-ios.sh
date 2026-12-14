#!/usr/bin/env bash
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
release_env="$HOME/.kanna/.env.release.local"
bundle_id="build.kanna.app"
display_name="Kanna"
min_ios="26.0"

usage() {
  cat >&2 <<'EOF'
usage: scripts/release-ios.sh [--dry-run [--at REF]] [vX.Y.Z-staging.N | vX.Y.Z]
       scripts/release-ios.sh --upload DIR
       scripts/release-ios.sh --submitted X.Y.Z
       scripts/release-ios.sh --status
EOF
  exit 2
}
fail() { echo "release-ios: $*" >&2; exit 1; }
step() { echo "==> $*"; }
warn() { echo "    warning: $*" >&2; }
. "$repo_root/scripts/env.sh"

mode=build
dry_run=false
at=""
words=()
set_mode() { [[ "$mode" == build ]] || usage; mode="$1"; }
while [[ $# -gt 0 ]]; do
  case "$1" in
    --upload|--submitted|--status) set_mode "${1#--}" ;;
    --dry-run) dry_run=true ;;
    --at) [[ $# -ge 2 ]] || usage; at="$2"; shift ;;
    -h|--help) usage ;;
    -*) usage ;;
    *) words+=("$1") ;;
  esac
  shift
done
[[ "$mode" == build ]] || ! $dry_run || usage
[[ -z "$at" ]] || $dry_run || fail "--at builds a commit that isn't a Mac tag's, so it goes only with --dry-run"

main_checkout="$(kanna_main_checkout "$repo_root" || true)"
main_checkout="${main_checkout:-$repo_root}"
src="$main_checkout/.worktrees/release-ios"
candidate_pattern='^v[0-9]+\.[0-9]+\.[0-9]+-staging\.[0-9]+$'
production_pattern='^v[0-9]+\.[0-9]+\.[0-9]+$'

has_tag() { git rev-parse --verify --quiet "refs/tags/$1" >/dev/null; }
tag_commit() { git rev-parse "refs/tags/$1^{commit}"; }
tag_line() { git for-each-ref --format='%(contents)' "refs/tags/$1" | sed -n "s/^$2: //p" | head -1; }
short() { git rev-parse --short=12 "$1"; }
production_tags() { git tag -l 'v*' | { grep -E "$production_pattern" || true; } | sort -V; }
candidates() { git tag -l 'v*-staging.*' | { grep -E "$candidate_pattern" || true; } | sort -V; }
open_version() {
  local highest
  highest="$(candidates | sed -e 's/^v//' -e 's/-staging\..*//' | sort -V | tail -1)"
  [[ -n "$highest" ]] || return 0
  has_tag "v$highest" || echo "$highest"
}
stream_at() { git show "$1:crates/kanna-net/src/phone.rs" 2>/dev/null | sed -n 's/^pub const VERSION: u64 = \([0-9]*\);$/\1/p'; }
production_stream() {
  local last
  last="$(production_tags | tail -1)"
  [[ -n "$last" ]] && stream_at "$(tag_commit "$last")"
}
uploads() { git tag -l 'ios/v*' | sort -V; }
env_value() { [[ -f "$release_env" ]] && sed -n "s/^$1=\"\{0,1\}\([^\"]*\)\"\{0,1\}[[:space:]]*$/\1/p" "$release_env" | tail -1; }
plist() { /usr/libexec/PlistBuddy -c "Print :$2" "$1" 2>/dev/null; }

fetch_origin() { git fetch --quiet --tags origin || fail "can't fetch origin"; }

api_key() {
  key_id="$(env_value ASC_KEY_ID || true)"
  issuer="$(env_value ASC_ISSUER_ID || true)"
  key_path="$HOME/.appstoreconnect/private_keys/AuthKey_$key_id.p8"
  key_problem=""
  if [[ -z "$key_id" ]]; then key_problem="$release_env doesn't set ASC_KEY_ID: the App Store Connect API key's ID, as in ~/.appstoreconnect/private_keys/AuthKey_ID.p8"
  elif [[ -z "$issuer" ]]; then key_problem="$release_env doesn't set ASC_ISSUER_ID: the issuer ID on App Store Connect's Users and Access → Integrations"
  elif [[ ! -f "$key_path" ]]; then key_problem="the API key $key_path is missing"; fi
  [[ -z "$key_problem" ]]
}

distribution_identity() {
  security find-identity -v -p codesigning | sed -n 's/^ *[0-9]*) [0-9A-F]\{40\} "\(Apple Distribution: .*\)"$/\1/p' | head -1
}

release_worktree() {
  if [[ -e "$src/.git" ]]; then
    [[ -z "$(git -C "$src" status --porcelain)" ]] || fail "the phone's release worktree $src has changes: discard them (git -C \"$src\" status)"
    git -C "$src" checkout --quiet --detach "$1"
  else
    git worktree prune
    mkdir -p "$(dirname "$src")"
    git worktree add --quiet --detach "$src" "$1"
  fi
  [[ "$(git -C "$src" rev-parse HEAD)" == "$1" ]] || fail "the phone's release worktree $src isn't at $1"
}

required_reasons() {
  local binary="$1" imports selectors
  imports="$(nm -u "$binary" | sed 's/\$INODE64$//')"
  selectors="$(strings -a "$binary")"
  has() { grep -qxE "$1" <<<"$imports"; }
  says() { grep -qxE "$1" <<<"$selectors"; }
  if has '_(stat|stat64|fstat|fstat64|lstat|lstat64|fstatat|getattrlist|getattrlistbulk|fgetattrlist|getattrlistat)|_NSFile(Creation|Modification)Date|_NSURL(ContentModificationDate|CreationDate)Key'; then echo NSPrivacyAccessedAPICategoryFileTimestamp; fi
  if has '_mach_absolute_time' || says 'systemUptime'; then echo NSPrivacyAccessedAPICategorySystemBootTime; fi
  if has '_(statfs|statfs64|fstatfs|fstatfs64|statvfs|fstatvfs|getattrlist)|_NSFileSystem(Free)?Size|_NSURLVolume(AvailableCapacity|AvailableCapacityForImportantUsage|AvailableCapacityForOpportunisticUsage|TotalCapacity)Key'; then echo NSPrivacyAccessedAPICategoryDiskSpace; fi
  if says 'activeInputModes'; then echo NSPrivacyAccessedAPICategoryActiveKeyboards; fi
  if has '_OBJC_CLASS_\$_NSUserDefaults'; then echo NSPrivacyAccessedAPICategoryUserDefaults; fi
}

declared_reasons() {
  plutil -convert json -o - "$1" | python3 -I -c 'import json, sys
for entry in json.load(sys.stdin).get("NSPrivacyAccessedAPITypes", []):
    if entry.get("NSPrivacyAccessedAPITypeReasons"): print(entry["NSPrivacyAccessedAPIType"])'
}

checks=()
failures=()
check() {
  local name="$1"; shift
  if "$@"; then checks+=("ok    $name"); else checks+=("FAIL  $name"); failures+=("$name"); fi
}
is() { [[ "$1" == "$2" ]] || { echo "      $3 is \"$1\", not \"$2\"" >&2; return 1; }; }

check_app() {
  local app="$1" info="$1/Info.plist" binary="$1/Kanna" missing reason
  check "version $version" is "$(plist "$info" CFBundleShortVersionString)" "$version" CFBundleShortVersionString
  check "build $build_number" is "$(plist "$info" CFBundleVersion)" "$build_number" CFBundleVersion
  check "build number above the last upload's" above_last_upload
  check "bundle ID $bundle_id" is "$(plist "$info" CFBundleIdentifier)" "$bundle_id" CFBundleIdentifier
  check "name $display_name" is "$(plist "$info" CFBundleDisplayName)" "$display_name" CFBundleDisplayName
  check "iPhone only" is "$(plist "$info" UIDeviceFamily | tr -d ' \n')" "Array{1}" UIDeviceFamily
  check "iOS $min_ios" is "$(plist "$info" MinimumOSVersion)" "$min_ios" MinimumOSVersion
  check "camera usage string" test -n "$(plist "$info" NSCameraUsageDescription)"
  check "local network usage string" test -n "$(plist "$info" NSLocalNetworkUsageDescription)"
  check "Bonjour service" grep -q _kanna-phone._udp <<<"$(plist "$info" NSBonjourServices)"
  check "encryption declared" is "$(plist "$info" ITSAppUsesNonExemptEncryption)" true ITSAppUsesNonExemptEncryption
  check "privacy manifest" test -f "$app/PrivacyInfo.xcprivacy"
  if [[ -f "$app/PrivacyInfo.xcprivacy" ]]; then
    missing=()
    for reason in $(required_reasons "$binary"); do
      grep -qx "$reason" <<<"$(declared_reasons "$app/PrivacyInfo.xcprivacy")" || missing+=("$reason")
    done
    [[ ${#missing[@]} -eq 0 ]] || echo "      the binary uses ${missing[*]} with no reason in PrivacyInfo.xcprivacy" >&2
    check "a reason for each required-reason API" test ${#missing[@]} -eq 0
  fi
  check "arm64 only" is "$(lipo -archs "$binary")" arm64 "lipo -archs"
  check "no simulator build" no_simulator "$binary"
  check "no private datapath API" no_private_api "$binary"
  check "app icon" grep -q '"Name" : "AppIcon"' <<<"$(xcrun assetutil --info "$app/Assets.car" 2>/dev/null)"
  check "phone stream $stream" test -n "$stream"
}

above_last_upload() {
  local last
  last="$(for t in $(uploads); do tag_line "$t" Build; done | sort -n | tail -1)"
  [[ -z "$last" || "$build_number" -gt "$last" ]] || { echo "      the last upload was build $last" >&2; return 1; }
}
not() { ! "$@"; }
entitled() { grep -A1 "<key>$1</key>" <<<"$2" | grep -q '<true/>'; }
no_simulator() { ! otool -l "$1" | grep -A3 LC_BUILD_VERSION | grep -q 'platform 7'; }
no_private_api() { ! nm -u "$1" | grep -qE '^_(sendmsg_x|recvmsg_x)$'; }

check_signed() {
  local app="$1" entitlements profile
  check "signature" codesign --verify --strict "$app"
  entitlements="$(codesign -d --entitlements :- "$app" 2>/dev/null)"
  check "signed for distribution" grep -q "Authority=Apple Distribution" <<<"$(codesign -dvv "$app" 2>&1)"
  check "no get-task-allow" not entitled get-task-allow "$entitlements"
  check "beta-reports-active" entitled beta-reports-active "$entitlements"
  profile="$(security cms -D -i "$app/embedded.mobileprovision" 2>/dev/null)"
  check "a store profile (no ProvisionedDevices)" not grep -q ProvisionedDevices <<<"$profile"
}

write_export_options() {
  cat >"$1" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>method</key><string>app-store-connect</string>
  <key>destination</key><string>export</string>
  <key>signingStyle</key><string>automatic</string>
  <key>teamID</key><string>$team</string>
  <key>uploadSymbols</key><true/>
  <key>manageAppVersionAndBuildNumber</key><false/>
</dict>
</plist>
EOF
}

choose_tag() {
  local open
  if [[ ${#words[@]} -eq 1 ]]; then
    tag="${words[0]}"
  else
    [[ ${#words[@]} -eq 0 ]] || usage
    open="$(open_version)"
    [[ -n "$open" ]] || fail "no Mac version is open: name a tag, a candidate vX.Y.Z-staging.N or a release vX.Y.Z"
    tag="$(candidates | grep "^v$open-staging\." | sort -V | tail -1)"
  fi
  [[ "$tag" =~ $candidate_pattern || "$tag" =~ $production_pattern ]] || fail "$tag is neither a Mac candidate (vX.Y.Z-staging.N) nor a release (vX.Y.Z)"
  has_tag "$tag" || fail "there is no tag $tag: the phone is built only from a Mac release's tag"
  git rev-parse --verify --quiet "refs/tags/failed/$tag" >/dev/null && warn "$tag failed its soak"
  return 0
}

run_build() {
  local identity flags=() export_ok=true
  step "Preflight"
  fetch_origin
  choose_tag
  commit="$(tag_commit "$tag")"
  if [[ -n "$at" ]]; then
    commit="$(git rev-parse --verify "$at^{commit}")" || fail "$at isn't a commit"
    warn "building $(short "$commit") as $tag would be: a rehearsal, never uploaded"
  fi
  full="${tag#v}"
  version="${full%%-*}"
  build_number="$(git rev-list --count "$commit")"
  stream="$(stream_at "$commit")"
  prod_stream="$(production_stream || true)"
  team="$(sed -n 's/^ *DEVELOPMENT_TEAM: *//p' "$repo_root/apps/kanna-ios/project.yml" | head -1)"
  dist="$repo_root/target/release-ios/$version-$build_number"
  echo "    $tag at $(short "$commit"): Kanna $version ($build_number), phone stream $stream, team $team"
  [[ -z "$prod_stream" || "$stream" -le "$prod_stream" ]] ||
    warn "phone stream $stream is above production's $prod_stream: TestFlight only, until a Mac release serves it"
  command -v xcodegen >/dev/null || fail "xcodegen isn't installed: brew install xcodegen"
  rustup target list --installed | grep -qx aarch64-apple-ios || fail "the aarch64-apple-ios Rust target is missing: rustup target add aarch64-apple-ios aarch64-apple-ios-sim"
  identity="$(distribution_identity)"
  if [[ -z "$identity" ]]; then
    $dry_run || fail "no \"Apple Distribution\" identity in the keychain: make one in Xcode → Settings → Accounts → $team → Manage Certificates"
    warn "no \"Apple Distribution\" identity: the dry run archives and checks, but can't export"
    export_ok=false
  else
    echo "    signing as $identity"
  fi
  if api_key; then
    flags=(-authenticationKeyPath "$key_path" -authenticationKeyID "$key_id" -authenticationKeyIssuerID "$issuer")
    echo "    App Store Connect key $key_id"
  else
    $dry_run || fail "$key_problem"
    warn "$key_problem; signing uses Xcode's account"
  fi

  step "Archive $tag in $src"
  release_worktree "$commit"
  rm -rf "$dist"
  mkdir -p "$dist"
  (cd "$src" && KANNA_VERSION="$full" scripts/build-ios-ffi.sh release) >"$dist/ffi.log" 2>&1 || fail "the Rust library didn't build: $dist/ffi.log"
  (cd "$src/apps/kanna-ios" && xcodegen generate --quiet) || fail "xcodegen failed"
  cloud="$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1])).get("production", ""))' "$src/crates/kanna-build/cloud.json")" || fail "crates/kanna-build/cloud.json isn't JSON"
  echo "    Kanna Cloud: ${cloud:-none}"
  (cd "$src/apps/kanna-ios" && KANNA_VERSION="$full" xcodebuild archive -project Kanna.xcodeproj -scheme Kanna -configuration Release KANNA_CLOUD="$cloud" \
    -destination 'generic/platform=iOS' -archivePath "$dist/Kanna.xcarchive" -allowProvisioningUpdates ${flags[@]+"${flags[@]}"}) >"$dist/archive.log" 2>&1 ||
    fail "the archive failed: $dist/archive.log"

  if $export_ok; then
    step "Export"
    write_export_options "$dist/ExportOptions.plist"
    xcodebuild -exportArchive -archivePath "$dist/Kanna.xcarchive" -exportOptionsPlist "$dist/ExportOptions.plist" \
      -exportPath "$dist/export" -allowProvisioningUpdates ${flags[@]+"${flags[@]}"} >"$dist/export.log" 2>&1 || fail "the export failed: $dist/export.log"
    mkdir -p "$dist/ipa"
    ditto -x -k "$dist/export/Kanna.ipa" "$dist/ipa"
  fi

  step "Checks"
  check_app "$dist/Kanna.xcarchive/Products/Applications/Kanna.app"
  if $export_ok; then check_signed "$dist/ipa/Payload/Kanna.app"; else checks+=("skip  signing: no export"); fi
  {
    echo "Kanna $version ($build_number) from $tag, $(git rev-parse "$commit"), phone stream $stream"
    printf '%s\n' "${checks[@]}"
  } | tee "$dist/verification.txt"
  [[ -z "$at" ]] || : >"$dist/rehearsal"
  printf 'tag=%s\ncommit=%s\nversion=%s\nbuild=%s\nstream=%s\n' "$tag" "$commit" "$version" "$build_number" "$stream" >"$dist/release.env"
  [[ ${#failures[@]} -eq 0 ]] || fail "${#failures[@]} checks failed: ${failures[*]}"

  if $dry_run || ! $export_ok; then
    if $export_ok; then echo "    dry run: archive, IPA and checks in $dist; nothing sent to App Store Connect"
    else echo "    dry run: archive and checks in $dist, not exported; nothing sent to App Store Connect"; fi
    return 0
  fi
  upload "$dist"
}

upload() {
  local dir="$1" answer
  [[ -f "$dir/release.env" && -f "$dir/export/Kanna.ipa" ]] || fail "$dir has no checked build: run scripts/release-ios.sh first"
  [[ ! -e "$dir/rehearsal" ]] || fail "$dir was built with --at, from a commit that isn't its tag's"
  grep -q '^FAIL' "$dir/verification.txt" && fail "$dir/verification.txt has failed checks"
  tag="$(sed -n 's/^tag=//p' "$dir/release.env")"
  commit="$(sed -n 's/^commit=//p' "$dir/release.env")"
  version="$(sed -n 's/^version=//p' "$dir/release.env")"
  build_number="$(sed -n 's/^build=//p' "$dir/release.env")"
  stream="$(sed -n 's/^stream=//p' "$dir/release.env")"
  ! has_tag "ios/$tag" || fail "ios/$tag is already uploaded"
  api_key || fail "$key_problem"
  [[ -t 0 ]] || fail "uploading asks first and this isn't a terminal"
  read -r -p "Upload Kanna $version ($build_number) to App Store Connect, for TestFlight? [y/N] " answer
  [[ "$answer" =~ ^[Yy]([Ee][Ss])?$ ]] || fail "not uploaded"
  step "Upload"
  xcrun altool --upload-app -f "$dir/export/Kanna.ipa" -t ios --apiKey "$key_id" --apiIssuer "$issuer" || fail "the upload failed"
  git tag -a "ios/$tag" "$commit" -m "Kanna for iPhone $version ($build_number), from $tag" -m "Build: $build_number
Phone: $stream"
  git push --quiet origin "refs/tags/ios/$tag"
  echo "    uploaded; it shows in TestFlight once Apple has processed it"
}

run_submitted() {
  local wanted="${words[0]:-}" last prod
  [[ ${#words[@]} -eq 1 && "$wanted" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || usage
  fetch_origin
  ! has_tag "ios/v$wanted" || fail "ios/v$wanted is already recorded"
  last="$(uploads | grep -E "^ios/v$wanted(-staging\.[0-9]+)?$" | sort -V | tail -1)"
  [[ -n "$last" ]] || fail "no build of $wanted was uploaded"
  stream="$(tag_line "$last" Phone)"
  prod="$(production_stream || true)"
  [[ -z "$prod" || "$stream" -le "$prod" ]] || fail "the build speaks phone stream $stream and production Kanna serves $prod: release the Mac first"
  git tag -a "ios/v$wanted" "$(tag_commit "$last")" -m "Kanna for iPhone $wanted submitted to the App Store, the build of $last" -m "Build: $(tag_line "$last" Build)
Phone: $stream"
  git push --quiet origin "refs/tags/ios/v$wanted"
  echo "    recorded ios/v$wanted"
}

run_status() {
  local t
  git fetch --quiet --tags origin 2>/dev/null || warn "can't fetch origin: showing local tags"
  echo "Production Kanna serves phone stream $(production_stream || echo '?') ($(production_tags | tail -1))"
  for t in $(uploads); do
    printf '%-28s build %-6s phone %s\n' "$t" "$(tag_line "$t" Build)" "$(tag_line "$t" Phone)"
  done
  [[ -n "$(uploads)" ]] || echo "no uploads yet"
  for t in "$repo_root"/target/release-ios/*/verification.txt; do
    [[ -f "$t" ]] && echo "built: $(head -1 "$t") in $(dirname "$t")"
  done
  return 0
}

cd "$repo_root"
case "$mode" in
  build) run_build ;;
  upload) [[ ${#words[@]} -eq 1 ]] || usage; upload "${words[0]}" ;;
  submitted) run_submitted ;;
  status) run_status ;;
esac
