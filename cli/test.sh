#!/usr/bin/env bash
# Tries the command-line tool on real files: every command, the lock, and loads that are killed.
set -euo pipefail
stele=$(readlink -f "$(dirname "$0")/../bazel-bin/cli/stele")
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
cd "$folder"

fail() { echo "cli/test.sh: $1" >&2; exit 1; }
gives() { local want=$1; shift; [ "$("$stele" "$@")" = "$want" ] || fail "'$*' doesn't print '$want'"; }
exits() { local want=$1 got=0; shift; "$stele" "$@" > /dev/null 2> error < /dev/null || got=$?; [ $got = "$want" ] || fail "'$*' exits with $got"; }

exits 1 db get pear
exits 0 db put pear green
exits 0 db put apple red
exits 0 db put plum blue
gives green db get pear
gives $'apple\tred\npear\tgreen\nplum\tblue' db scan
gives $'pear\tgreen' db scan b 1
exits 0 db delete pear
exits 1 db delete pear
exits 1 db get pear
exits 2 db nonsense
exits 2 db put "$(printf '%0513d' 0)" long
printf 'fig\tpurple\nno tab\n' | "$stele" db load 2> /dev/null && fail "it loads a line without a tab"
gives $'apple\tred\nplum\tblue' db scan
echo "This is no store." > text
exits 2 text scan
[ "$(cat text)" = "This is no store." ] || fail "it changed a file that is no store"

# A load that waits for its input holds the lock.
mkfifo input
"$stele" db load < input &
exec 3> input
printf 'fig\tpurple\n' >&3
for _ in $(seq 100); do
    "$stele" db get apple > /dev/null 2> error || break
    sleep 0.05
done
grep -q "another program" error || fail "two programs can open one store"
exec 3>&-
wait $!
gives purple db get fig

# Of several that make the same file at once, each either works or is told to wait.
for round in $(seq 30); do
    makers=()
    touch "made$round"
    for key in 1 2 3 4; do
        (
            until [ -e "go$round" ]; do :; done
            if "$stele" "new$round" put $key x 2> /dev/null; then echo $key >> "made$round"; fi
        ) &
        makers+=($!)
    done
    touch "go$round"
    wait "${makers[@]}"
    [ "$("$stele" "new$round" scan | cut -f 1)" = "$(sort "made$round")" ] || fail "a put was lost while the file was made"
done

# All 500 values of a load are from the same one.
for round in $(seq 60); do
    seq 500 | sed "s/\$/\t$round/" > lines
    "$stele" kills load < lines & load=$!
    sleep "0.00$((RANDOM % 10))"
    kill -9 $load 2> /dev/null || true
    wait $load 2> /dev/null || true
    [ "$("$stele" kills scan | cut -f 2 | sort -u | wc -l)" -le 1 ] || fail "a killed load was half done"
done
echo "The command-line tool passes."
