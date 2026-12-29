#!/bin/bash
# Draws the icons of the program and of its file types from the mark. Needs ImageMagick ("convert").
# Usage: scripts/make-icons.sh   (writes to src-tauri/icons)
set -e
out="$(cd "$(dirname "$0")/.." && pwd)/src-tauri/icons"; work="$(mktemp -d)"; trap 'rm -rf "$work"' EXIT
# The mark on its grid of 28: x, row, width, colour.
bars=("8 0 13 #BD8E45" "4 1 7 #B07389" "4 2 7 #A8574A" "14 2 10 LEAD" "4 3 7 #73659E" "17 3 7 #4C7C95" "8 4 14 #5E8770")

# mark <left> <top> <x scale> <row height> <row step> <lead colour>: prints drawing commands
mark() {
  local bar x row width colour
  for bar in "${bars[@]}"; do
    read -r x row width colour <<< "$bar"; [ "$colour" = LEAD ] && colour=$6
    awk -v l="$1" -v t="$2" -v s="$3" -v h="$4" -v d="$5" -v x="$x" -v r="$row" -v w="$width" -v c="$colour" 'BEGIN {
      x0 = l + (x - 4) * s; y0 = t + r * d; printf "fill %s roundrectangle %.3f,%.3f %.3f,%.3f %.3f,%.3f ", c, x0, y0, x0 + w * s, y0 + h, h / 2, h / 2 }'
  done
}
# app <size>: small sizes sit on whole pixels, large ones are drawn four times larger and reduced
app() {
  local n=$1 f=4 left top s h d r
  case $n in
    16) left=2 top=1 s=0.6 h=2 d=3 r=3 ;;
    20) left=3 top=3 s=0.7 h=2 d=3 r=4 ;;
    24) left=3 top=3 s=0.9 h=3 d=4 r=5 ;;
    32) left=5 top=5 s=1.1 h=4 d=5 r=7 ;;
    48) left=8 top=8 s=1.6 h=6 d=7 r=10 ;;
    *) read -r left top s h d r <<< "$(awk -v n="$n" 'BEGIN { print n*.2, n*.215, n*.03, n*.083, n*.122, n*.225 }')" ;;
  esac
  read -r left top s h d r <<< "$(awk -v f=$f -v a="$left $top $s $h $d $r" 'BEGIN { split(a, v, " "); for (i = 1; i <= 6; i++) printf "%s ", v[i] * f }')"
  convert -size $((n * f))x$((n * f)) xc:none -draw "fill #17171B roundrectangle 0,0 $((n * f - 1)),$((n * f - 1)) $r,$r $(mark "$left" "$top" "$s" "$h" "$d" '#F5F2EB')" -filter Box -resize ${n}x${n} "$2"
}
# sheet <size> <colour of the band> <file>: a page with a folded corner
sheet() {
  convert -size 1024x1024 xc:none -draw "
    fill #FFFFFF stroke #CFC8B9 stroke-width 10 path 'M 224,40 L 640,40 L 860,260 L 860,924 Q 860,984 800,984 L 224,984 Q 164,984 164,924 L 164,100 Q 164,40 224,40 Z'
    fill #E4DFD4 stroke #CFC8B9 path 'M 640,40 L 860,260 L 700,260 Q 640,260 640,200 Z' stroke none
    $(mark 312 360 20 62 86 '#17171B')
    fill $2 roundrectangle 312,860 712,900 20,20" -filter Lanczos -resize "$1x$1" "$3"
}
app 32 "$out/32x32.png"; app 128 "$out/128x128.png"; app 256 "$out/128x128@2x.png"; app 512 "$out/icon.png"
for n in 16 20 24 32 48 64 128 256; do app $n "$work/a$n.png"; done
convert "$work"/a{16,20,24,32,48,64,128,256}.png "$out/icon.ico"
mkdir -p "$out/file-types"
for type in "fig #BD8E45" "penpot #5E8770"; do
  read -r name colour <<< "$type"
  for n in 16 24 32 48 64 256; do sheet $n "$colour" "$work/$name$n.png"; done
  convert "$work/$name"{16,24,32,48,64,256}.png "$out/file-types/$name.ico"
done
