#!/usr/bin/env bash
# Extracts the Penpot frontend for Local Offline Studio from the official Docker image.
#
#   scripts/fetch-offline-frontend.sh [--output DIR] [--image IMAGE] [--container NAME] [--full]
#
# Without --full, source maps and the pictures of old release notes are left out (about 100 MB instead of 250 MB).
# Copy the result to the data folder of NXT-G Creative Studio, or set NXT_G_STUDIO_FRONTEND to its path.
# The files are part of Penpot (MPL-2.0); LICENSE is copied along and has to stay with them.
set -euo pipefail

# The offline server speaks the protocol of exactly this version.
version=2.20.0
image=penpotapp/frontend:$version
output=penpot-frontend
container=
full=

die() { echo "error: $*" >&2; exit 1; }
value() { [ $# -ge 2 ] && [ -n "$2" ] || die "$1 needs a value"; }

while [ $# -gt 0 ]; do
  case $1 in
    --output) value "$@"; output=$2; shift 2 ;;
    --image) value "$@"; image=$2; shift 2 ;;
    --container) value "$@"; container=$2; shift 2 ;;
    --full) full=1; shift ;;
    -h|--help) sed -n '2,8s/^# \{0,1\}//p' "$0"; exit 0 ;;
    *) die "unknown option: $1" ;;
  esac
done

command -v docker >/dev/null || die "Docker is required"
[ ! -e "$output" ] || die "$output already exists; remove it or choose another folder with --output"

created=
unpacked=$output.partial
[ ! -e "$unpacked" ] || die "$unpacked is left over from an earlier run; remove it first"
cleanup() {
  [ -z "$created" ] || docker rm "$created" >/dev/null || true
  rm -rf -- "$unpacked"
}
trap cleanup EXIT

mkdir -p -- "$(dirname -- "$output")"
if [ -z "$container" ]; then
  # The container is only created to copy from it; it never runs.
  created=$(docker create "$image")
  container=$created
fi
docker cp "$container:/var/www/app" "$unpacked" >/dev/null

[ -f "$unpacked/index.html" ] || die "no Penpot frontend was found in the image"
found=$(tr -d '[:space:]' < "$unpacked/version.txt" 2>/dev/null || true)
[ "$found" = "$version" ] || die "this is version '${found:-unknown}', but the offline server needs $version"

if [ -z "$full" ]; then
  find "$unpacked" -name '*.map' -type f -delete
  rm -rf -- "$unpacked/images/features"
fi
mv -- "$unpacked" "$output"
echo "Penpot $version frontend: $output ($(du -sh "$output" | cut -f1))"
