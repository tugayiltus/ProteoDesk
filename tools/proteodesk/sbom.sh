#!/usr/bin/env bash
# Lists the components of the client package that this computer has just built, and checks the list.
# Usage: tools/proteodesk/sbom.sh deb|app|apk|msi VCPKG_TRIPLET CARGO_FEATURES FOLDER
set -euo pipefail
[ $# = 4 ] || { echo "usage: $0 deb|app|apk|msi VCPKG_TRIPLET CARGO_FEATURES FOLDER" >&2; exit 2; }
case $(uname -s) in
Linux) name=linux-x64 sum=bfc8b2538da86fe239bc53658bbb63c1c8c510a293c1e6891aa5bea5d3c58746 ;;
Darwin) name=osx-x64 sum=0ea92306fc7d7c30ed112a7463781a200585a3bf1cdaf77229181c5aabd1d4b6 ;;
*) name=win-x64.exe sum=9b360974c41a5d612eb026fb5e3bb1fa28e08865f7a4f915665b8bc94bd3bc31 ;;
esac
mkdir -p "$4"
list="$4/proteodesk-$1.cdx.json"
python=python3
command -v "$python" >/dev/null || python=python
"$python" -B tools/proteodesk/sbom.py "$1" "$VCPKG_ROOT/installed/$2" "$list" --features "$3"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL --retry 3 -o "$work/cyclonedx.exe" "https://github.com/CycloneDX/cyclonedx-cli/releases/download/v0.33.1/cyclonedx-$name"
if command -v sha256sum >/dev/null; then
    echo "$sum  $work/cyclonedx.exe" | sha256sum -c -
else
    echo "$sum  $work/cyclonedx.exe" | shasum -a 256 -c -
fi
chmod +x "$work/cyclonedx.exe"
"$work/cyclonedx.exe" validate --input-file "$list" --input-version v1_6 --fail-on-errors
