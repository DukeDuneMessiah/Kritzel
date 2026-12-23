#!/bin/sh
# Builds the README pictures (docs/media/) from the frames that the `readme_media` tests record without a window.
# Usually called by tools/readme/record.sh (records first, anonymously); see tools/readme/README.md.
#   tools/readme/make_media.sh              all recorded scenes (needs ImageMagick 7: `magick`)
#   tools/readme/make_media.sh chart-area   only these scenes
# A scene with one frame becomes a PNG, otherwise an animated GIF (frame times from frames.txt, in 1/100 s).
set -eu
repo=$(cd "$(dirname "$0")/../.." && pwd)
src="$repo/target/readme-media"
out="$repo/docs/media"
width=${WIDTH:-960}
only="$*"
mkdir -p "$out"
for scene in "$src"/*/; do
    name=$(basename "$scene")
    list="$scene/frames.txt"
    [ -f "$list" ] || continue
    case " ${only:-$name} " in *" $name "*) ;; *) continue ;; esac
    count=$(wc -l < "$list")
    if [ "$count" -eq 1 ]; then
        file=$(cut -d' ' -f1 "$list")
        magick "$scene/$file" -resize "${width}x" -strip "$out/$name.png"
        echo "$name.png"
        continue
    fi
    # One palette for all frames, so that unchanged pixels stay identical and the GIF only stores what changes. It comes
    # from frames spread over the whole scene: colors that only show up in the middle (an area, a menu) count as well.
    palette="$scene/palette.png"
    set --
    for file in $(awk -v n="$count" 'NR == 1 || NR == n || NR % (int(n / 10) + 1) == 0 { print $1 }' "$list"); do
        set -- "$@" "$scene/$file"
    done
    magick "$@" -resize "${width}x" +append -dither None -colors 160 -unique-colors "$palette"
    set --
    while read -r file delay; do
        set -- "$@" -delay "$delay" "$scene/$file"
    done < "$list"
    magick "$@" -resize "${width}x" -dither None -remap "$palette" -layers OptimizeTransparency -loop 0 "$out/$name.gif"
    echo "$name.gif ($(du -h "$out/$name.gif" | cut -f1))"
done
