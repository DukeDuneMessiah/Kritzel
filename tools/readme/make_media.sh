#!/bin/sh
# Builds the README pictures (docs/media/) from the frames that the `readme_media` tests record without a window.
# Usually called by tools/readme/record.sh (records first, anonymously); see tools/readme/README.md.
#   tools/readme/make_media.sh            (needs ImageMagick 7: `magick`)
# A scene with one frame becomes a PNG, otherwise an animated GIF (frame times from frames.txt, in 1/100 s).
set -eu
repo=$(cd "$(dirname "$0")/../.." && pwd)
src="$repo/target/readme-media"
out="$repo/docs/media"
width=${WIDTH:-960}
mkdir -p "$out"
for scene in "$src"/*/; do
    name=$(basename "$scene")
    list="$scene/frames.txt"
    [ -f "$list" ] || continue
    count=$(wc -l < "$list")
    if [ "$count" -eq 1 ]; then
        file=$(cut -d' ' -f1 "$list")
        magick "$scene/$file" -resize "${width}x" -strip "$out/$name.png"
        echo "$name.png"
        continue
    fi
    # One palette for all frames (from first and last frame), so that unchanged pixels stay identical and the GIF
    # only stores what changes.
    first=$(head -n1 "$list" | cut -d' ' -f1)
    last=$(tail -n1 "$list" | cut -d' ' -f1)
    palette="$scene/palette.png"
    magick "$scene/$first" "$scene/$last" -resize "${width}x" +append -dither None -colors 128 -unique-colors "$palette"
    set --
    while read -r file delay; do
        set -- "$@" -delay "$delay" "$scene/$file"
    done < "$list"
    magick "$@" -resize "${width}x" -dither None -remap "$palette" -layers OptimizeTransparency -loop 0 "$out/$name.gif"
    echo "$name.gif ($(du -h "$out/$name.gif" | cut -f1))"
done
