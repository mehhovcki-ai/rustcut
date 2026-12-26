#!/bin/bash
# Makes the film and the tune of the tutorial again, with rustcut itself: src/ui/tutorial/film_tests.rs says what is in them.
# Runs on the build machine, copy both from shots/ to assets/example/ then.
set -e
rm -f shots/tune* shots/example.mp4
cargo test example_film -- --ignored --nocapture
cd shots
ffmpeg -v error -y -i example.mp4 -an -c:v libx264 -preset veryslow -tune animation -crf 29 -g 60 -pix_fmt yuv420p \
    -color_range tv -colorspace bt709 -color_primaries bt709 -color_trc bt709 -movflags +faststart -map_metadata -1 -fflags +bitexact film.mp4
ffmpeg -v error -y -i "tune 1.wav" -c:a libopus -b:a 64k -map_metadata -1 -fflags +bitexact tune.ogg
ls -l film.mp4 tune.ogg
