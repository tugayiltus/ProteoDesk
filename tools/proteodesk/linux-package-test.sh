#!/usr/bin/env bash
# Install the deb of ProteoDesk beside the deb of the stock client, start both, and remove ProteoDesk again.
# It changes the system: run it only on a machine that is thrown away, such as a runner of GitHub Actions.
set -euo pipefail

if [ "$#" -ne 2 ]; then
  echo "usage: $0 PROTEODESK_DEB STOCK_DEB" >&2
  exit 2
fi

own=proteodesk
stock=rustdesk
own_deb=$(realpath "$1")
stock_deb=$(realpath "$2")
settle_seconds=5
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
checks=0

fail() {
  echo "FAILED: $1" >&2
  systemctl status "$own" "$stock" --no-pager >&2 || true
  exit 1
}

ok() {
  checks=$((checks + 1))
  echo "ok: $1"
}

equal() {
  [ "$2" = "$3" ] || fail "$1: expected '$3', got '$2'"
  ok "$1"
}

files_of() {
  dpkg -L "$1" | while read -r path; do
    if [ -L "$path" ] || [ ! -d "$path" ]; then echo "$path"; fi
  done | sort
}

# The files of the package and those that its scripts make.
state_of_stock() {
  files_of "$stock" | tr '\n' '\0' | xargs -0 sha256sum
  sha256sum "/usr/lib/systemd/system/$stock.service"
  readlink "/usr/bin/$stock"
}

test_running() {
  local package=$1 when=$2 pid
  equal "$when: $package --version" "$("$package" --version)" "$(dpkg-query -W -f '${Version}' "$package")"
  equal "$when: service of $package is enabled" "$(systemctl is-enabled "$package" || true)" enabled
  equal "$when: service of $package runs" "$(systemctl is-active "$package" || true)" active
  pid=$(systemctl show -p MainPID --value "$package")
  equal "$when: program of the service of $package" "$(sudo readlink "/proc/$pid/exe")" "/usr/share/$package/$package"
  grep -q "^x-scheme-handler/$package=$package-link.desktop;" /usr/share/applications/mimeinfo.cache ||
    fail "$when: $package:// does not open $package"
  ok "$when: $package:// opens $package"
}

sudo apt-get update -y
# It keeps the list of the schemes that the installed programs open.
sudo apt-get install -y desktop-file-utils
sudo apt-get install -y "$stock_deb"
state_of_stock > "$work/before"

sudo apt-get install -y "$own_deb"
sleep "$settle_seconds"
test_running "$own" installed
test_running "$stock" installed
files_of "$own" > "$work/own"
files_of "$stock" > "$work/stock"
[ -s "$work/own" ] && [ -s "$work/stock" ] || fail "a package has no files"
equal "installed: no common file" "$(comm -12 "$work/own" "$work/stock")" ""
state_of_stock > "$work/beside"
cmp "$work/before" "$work/beside" || fail "installed: the files of $stock changed"
ok "installed: the files of $stock are unchanged"

sudo apt-get purge -y "$own"
sleep "$settle_seconds"
while read -r path; do
  if [ -e "$path" ] || [ -L "$path" ]; then fail "removed: $path is still there"; fi
done < "$work/own"
ok "removed: the files of $own are gone"
for path in "/usr/bin/$own" "/usr/lib/systemd/system/$own.service"; do
  if [ -e "$path" ] || [ -L "$path" ]; then fail "removed: $path is still there"; fi
done
ok "removed: command and service of $own are gone"
test_running "$stock" removed
state_of_stock > "$work/after"
cmp "$work/before" "$work/after" || fail "removed: the files of $stock changed"
ok "removed: the files of $stock are unchanged"

echo "ALL PASSED: $checks checks"
