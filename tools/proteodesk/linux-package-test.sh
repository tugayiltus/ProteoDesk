#!/usr/bin/env bash
# Install the deb of ProteoDesk beside the deb of the stock client, start both, upgrade ProteoDesk, go back to the first
# version and remove it again.
# It changes the system: run it only on a machine that is thrown away, such as a runner of GitHub Actions.
set -euo pipefail

if [ "$#" -ne 3 ]; then
  echo "usage: $0 PROTEODESK_DEB NEXT_PROTEODESK_DEB STOCK_DEB" >&2
  exit 2
fi

own=proteodesk
stock=rustdesk
own_deb=$(realpath "$1")
next_deb=$(realpath "$2")
stock_deb=$(realpath "$3")
# The service runs as root, so these are its identity and its settings.
identity=/root/.config/proteodesk/ProteoDesk.toml
device_id=987654321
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

# An identity as an earlier installation left it, with a key that belongs to no device.
write_identity() {
  sudo python3 - "$identity" "$device_id" <<'PY'
import pathlib
import subprocess
import sys

path, device_id = pathlib.Path(sys.argv[1]), sys.argv[2]
private = subprocess.run(["openssl", "genpkey", "-algorithm", "ed25519", "-outform", "DER"], capture_output=True, check=True)
public = subprocess.run(
    ["openssl", "pkey", "-inform", "DER", "-pubout", "-outform", "DER"], input=private.stdout, capture_output=True, check=True
)
seed, key = private.stdout[-32:], public.stdout[-32:]
path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
path.write_text(f"enc_id = '{device_id}'\nsalt = 'abcdef'\nkey_pair = [{list(seed + key)}, {list(key)}]\n")
PY
}

# What has to stay the same: ID, a digest of the key, and a setting.
state_of_own() {
  sudo -H "$own" --get-id
  sudo python3 - "$identity" <<'PY'
import hashlib
import re
import sys

text = open(sys.argv[1], encoding="utf-8").read()
# The value goes on until the next field or section.
value = re.split(r"^[a-z_]+ = |^\[[a-z]", text.partition("\nkey_pair = ")[2], flags=re.MULTILINE)[0]
numbers = re.findall(r"\d+", value)
if len(numbers) != 96:
    sys.exit(f"the identity has no complete key: {len(numbers)} numbers")
print(hashlib.sha256(" ".join(numbers).encode()).hexdigest())
PY
  sudo -H "$own" --option custom-rendezvous-server
}

test_kept() {
  state_of_own > "$work/now"
  diff "$work/identity" "$work/now" >&2 || fail "$1: ID, key or settings changed"
  ok "$1: ID, key and settings are unchanged"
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

sudo systemctl stop "$own"
write_identity
sudo systemctl start "$own"
sleep "$settle_seconds"
sudo -H "$own" --option custom-rendezvous-server 127.0.0.1
state_of_own > "$work/identity"
equal "identity: the client uses it" "$(head -n 1 "$work/identity")" "$device_id"
equal "identity: the client uses the setting" "$(tail -n 1 "$work/identity")" 127.0.0.1

first=$(dpkg-query -W -f '${Version}' "$own")
sudo apt-get install -y "$next_deb"
sleep "$settle_seconds"
dpkg --compare-versions "$(dpkg-query -W -f '${Version}' "$own")" gt "$first" || fail "upgraded: the version is not newer"
test_running "$own" upgraded
test_kept upgraded

sudo apt-get install -y --allow-downgrades "$own_deb"
sleep "$settle_seconds"
equal "back: version" "$(dpkg-query -W -f '${Version}' "$own")" "$first"
test_running "$own" back
test_kept back

# The comparison has to see a changed key, or the checks above prove nothing.
sudo systemctl stop "$own"
sudo cp "$identity" "$work/kept.toml"
write_identity
state_of_own > "$work/now"
if cmp -s "$work/identity" "$work/now"; then fail "changed key: the comparison does not see it"; fi
ok "changed key: the comparison sees it"
sudo cp "$work/kept.toml" "$identity"
sudo systemctl start "$own"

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
