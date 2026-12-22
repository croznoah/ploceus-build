#!/usr/bin/env bash
# Which commit changed what a design builds to? Binary search over the commits between a good
# and a bad one, building `ploceus` at each in a worktree of its own with the iter profile and a
# target directory kept warm between runs. Prints the first commit with the bad outcome.
#
#   tools/bisect-design.sh <design.weave> [--good <rev>] [--bad <rev>] [--grep <regex>] [--all]
#
#   --bad   the commit that shows the problem (default HEAD)
#   --good  one that does not (default: found by stepping back 1, 2, 4, 8 ... commits from --bad
#           until the outcome differs)
#   --grep  a commit is bad when the build's output (digest and stderr) matches the regex
#           (grep -E); without it, bad means the same outcome as --bad: ok, refused:<codes>,
#           invalid, panic, timeout
#   --all   search every commit, not only the first-parent line (merges are steps by default)
#
# The design is copied first (with its folder when it is a multi-file design.weave), so a
# design that is newer than the commits still builds there. Outcomes are cached by commit and
# design in the state directory: a search stopped part way (a call that timed out) resumes
# where it was when run again. Exit 0 with the commit found, 1 when none (no change between
# good and bad), 2 on a usage or setup error.
#
# Environment: BISECT_STATE (default <repo>/target/bisect: worktree, target dir, cache),
# BUILD_TIMEOUT (s, default 1800), RUN_TIMEOUT (s, default 300), CARGO_BUILD_JOBS (default 2).
set -u
export GIT_TERMINAL_PROMPT=0

die() { echo "bisect-design: $*" >&2; exit 2; }

design="" good="" bad="HEAD" pattern="" all=0
while [ $# -gt 0 ]; do
  case "$1" in
    --good) good="${2:-}"; shift 2 ;;
    --bad) bad="${2:-}"; shift 2 ;;
    --grep) pattern="${2:-}"; shift 2 ;;
    --all) all=1; shift ;;
    -h|--help) sed -n '2,25p' "$0"; exit 0 ;;
    -*) die "unknown option $1" ;;
    *) [ -z "$design" ] || die "one design at a time"; design="$1"; shift ;;
  esac
done
[ -n "$design" ] || die "usage: tools/bisect-design.sh <design.weave> [--good rev] [--bad rev] [--grep regex] [--all]"
[ -f "$design" ] || die "no such file: $design"

root=$(git rev-parse --show-toplevel 2>/dev/null) || die "not in a git repository"
state="${BISECT_STATE:-$root/target/bisect}"
wt="$state/worktree"
export CARGO_TARGET_DIR="$state/target"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
build_timeout="${BUILD_TIMEOUT:-1800}"
run_timeout="${RUN_TIMEOUT:-300}"
bad_sha=$(git rev-parse --verify -q "$bad^{commit}") || die "no commit $bad"
good_sha=""
if [ -n "$good" ]; then good_sha=$(git rev-parse --verify -q "$good^{commit}") || die "no commit $good"; fi

mkdir -p "$state" || die "cannot create $state"
cache="$state/outcomes.tsv"
touch "$cache"
# One search at a time per state directory (they share its worktree, target and design copy).
exec 9>"$state/lock"
# (python3: macOS has no `flock` command. The lock stays with descriptor 9, so with this script.)
python3 -c 'import fcntl; fcntl.flock(9, fcntl.LOCK_EX | fcntl.LOCK_NB)' 2>/dev/null || die "another bisect-design is running with $state (wait for it, or set BISECT_STATE to a directory of its own)"

# The design, copied where every commit can build it.
copy="$state/design"
rm -rf "$copy"; mkdir -p "$copy"
if [ "$(basename "$design")" = design.weave ]; then
  cp -r "$(dirname "$design")/." "$copy/" || die "cannot copy $(dirname "$design")"
else
  cp "$design" "$copy/" || die "cannot copy $design"
fi
file="$copy/$(basename "$design")"
# Every file copied counts (a multi-file design's parts too), and the pattern.
key=$( (cd "$copy" && find . -type f -name '*.weave' | LC_ALL=C sort | xargs cat; echo "$pattern") | sha1sum | cut -c1-12)

# A worktree of our own, detached (never the caller's checkout).
if [ ! -e "$wt/.git" ]; then
  git worktree add --detach -q "$wt" "$bad_sha" >/dev/null 2>&1 || die "cannot add a worktree at $wt"
fi

# outcome <sha>: one word for what the design comes to at that commit.
outcome() {
  local sha="$1" hit
  hit=$(awk -F'\t' -v s="$sha" -v k="$key" '$1==s && $2==k {print $3}' "$cache" | tail -1)
  if [ -n "$hit" ]; then echo "$hit"; return; fi
  git -C "$wt" checkout -q --detach --force "$sha" 2>/dev/null || { echo "checkout-failed"; return; }
  # The iter profile given on the command line, so commits from before it was added build the same way.
  if ! timeout "$build_timeout" cargo build -q --manifest-path "$wt/Cargo.toml" -p ploceus-cli --profile iter \
      --config 'profile.iter.inherits="release"' --config 'profile.iter.incremental=true' --config 'profile.iter.codegen-units=256' \
      >"$state/build.log" 2>&1; then
    echo "build-failed"; return
  fi
  local exe="$CARGO_TARGET_DIR/iter/ploceus" out err code res
  out="$state/run.out"; err="$state/run.err"
  if [ -n "$pattern" ]; then
    PLOCEUS_NO_HISTORY=1 PLOCEUS_WARM=off PLOCEUS_SIM_CACHE=off timeout "$run_timeout" "$exe" build "$file" >"$out" 2>"$err" </dev/null
    if cat "$out" "$err" | grep -Eq -- "$pattern"; then res=match; else res=no-match; fi
  else
    PLOCEUS_NO_HISTORY=1 PLOCEUS_WARM=off PLOCEUS_SIM_CACHE=off timeout "$run_timeout" "$exe" classify "$file" >"$out" 2>"$err" </dev/null
    code=$?
    local line; line=$(grep '^PLOCEUS-CLASSIFY' "$out" | tail -1)
    if [ "$code" = 124 ]; then res=timeout
    elif grep -q 'panicked at' "$err"; then res=panic
    elif [ -n "$line" ]; then
      local status codes
      status=$(printf '%s' "$line" | cut -f2); codes=$(printf '%s' "$line" | cut -f4 | tr ',' '+')
      case "$status" in
        valid) res=ok ;;
        crashed) res=panic ;;
        refused|unexplained) res="refused:$codes" ;;
        *) res="$status" ;;
      esac
    else
      # A commit from before `ploceus classify`: the build's own words.
      PLOCEUS_NO_HISTORY=1 PLOCEUS_WARM=off timeout "$run_timeout" "$exe" build "$file" >"$out" 2>"$err" </dev/null
      code=$?
      codes=$(grep -oE 'error\[E[0-9]{4}\]' "$out" | grep -oE 'E[0-9]{4}' | sort -u | paste -sd+)
      if [ "$code" = 124 ]; then res=timeout
      elif grep -q 'panicked at' "$err"; then res=panic
      elif [ -n "$codes" ]; then res="refused:$codes"
      else res=ok; fi
    fi
  fi
  printf '%s\t%s\t%s\n' "$sha" "$key" "$res" >>"$cache"
  echo "$res"
}

say() { printf '  %s %-28s %s\n' "$(git log -1 --format=%h "$1")" "$2" "$(git log -1 --format=%s "$1" | cut -c1-70)"; }

t0=$(date +%s)
bad_out=$(outcome "$bad_sha")
case "$bad_out" in build-failed|checkout-failed) die "$bad does not build ($bad_out): see $state/build.log" ;; esac
say "$bad_sha" "bad: $bad_out"
isbad() { if [ -n "$pattern" ]; then [ "$1" = match ]; else [ "$1" = "$bad_out" ]; fi; }
[ -z "$pattern" ] || [ "$bad_out" = match ] || die "the output at $bad does not match --grep $pattern"

# A good commit: given, or stepping back until the outcome differs.
if [ -z "$good_sha" ]; then
  step=1
  while :; do
    cand=$(git rev-parse -q --verify "$bad_sha~$step" 2>/dev/null) || { echo "no commit back to the root comes to another outcome: nothing to bisect"; exit 1; }
    o=$(outcome "$cand")
    say "$cand" "$o"
    case "$o" in build-failed|checkout-failed) ;; *) if ! isbad "$o"; then good_sha=$cand; break; fi ;; esac
    step=$((step * 2))
  done
else
  o=$(outcome "$good_sha"); say "$good_sha" "good: $o"
  if isbad "$o"; then echo "the good commit comes to the same outcome as the bad one: nothing changed between them"; exit 1; fi
fi

if [ "$all" = 1 ]; then mapfile -t revs < <(git rev-list --reverse "$good_sha..$bad_sha"); else mapfile -t revs < <(git rev-list --first-parent --reverse "$good_sha..$bad_sha"); fi
# revs[n-1] is bad; find the first bad index. lo: last known good index (-1 = good_sha).
lo=-1 hi=$((${#revs[@]} - 1)) skipped=()
while [ $((hi - lo)) -gt 1 ]; do
  mid=$(((lo + hi) / 2))
  o=$(outcome "${revs[$mid]}")
  case "$o" in
    build-failed|checkout-failed)
      say "${revs[$mid]}" "skipped ($o)"; skipped+=("${revs[$mid]}")
      unset 'revs[mid]'; revs=("${revs[@]}"); hi=$((hi - 1)); continue ;;
  esac
  if isbad "$o"; then hi=$mid; say "${revs[$mid]}" "bad: $o"; else lo=$mid; say "${revs[$mid]}" "good: $o"; fi
done
first="${revs[$hi]}"
echo "first bad commit: $(git log -1 --format='%H %s' "$first")"
# A commit skipped (it did not build) between the last good one and this could be the first bad.
if [ "$lo" -ge 0 ]; then last_good="${revs[$lo]}"; else last_good="$good_sha"; fi
for s in "${skipped[@]}"; do
  if git merge-base --is-ancestor "$s" "$first" && ! git merge-base --is-ancestor "$s" "$last_good"; then
    echo "  or (it did not build, so it could not be tried): $(git log -1 --format='%h %s' "$s")"
  fi
done
if [ "$all" = 0 ] && [ "$(git rev-list --parents -n1 "$first" | wc -w)" -gt 2 ]; then
  echo "  it is a merge: run again with --all --good $(git rev-parse --short "$first^1") --bad $(git rev-parse --short "$first") to find the commit inside it"
fi
echo "  ($(( $(date +%s) - t0 )) s; outcomes cached in $cache)"
exit 0
