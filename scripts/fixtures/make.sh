#!/usr/bin/env bash
# Generates the MP4 test fixtures used by quickav-media's integration tests.
#
# Usage: scripts/fixtures/make.sh
#
# Runs on the macOS dev machine (H.264/HEVC come from VideoToolbox). The files are tiny and
# committed (decision Q-TEST-2), so tests in the Alpine/FreeBSD VMs need no ffmpeg. Re-run
# only when the fixture set changes; then update tests/fixtures.rs to match. Every file's
# expected properties are asserted in that test file.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
out="$here/../../server/crates/quickav-media/tests/fixtures"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
mkdir -p "$out"

# Quiet ffmpeg that overwrites outputs.
ff() { ffmpeg -hide_banner -loglevel error -y "$@"; }
# Tags a file with the JSON tag list given on stdin (see tag.py).
tag() { cat > "$work/tags.json"; python3 -I "$here/tag.py" "$1" "$work/tags.json"; }

# Shared inputs: cover images, subtitles and a two-chapter metadata file.
ff -f lavfi -i "color=c=0x336699:s=64x64" -frames:v 1 "$work/cover.png"
ff -f lavfi -i "color=c=0x993366:s=64x64" -frames:v 1 -q:v 5 "$work/cover.jpg"
printf '1\n00:00:00,000 --> 00:00:01,000\nHello\n\n2\n00:00:01,000 --> 00:00:02,000\nWorld\n' > "$work/en.srt"
printf '1\n00:00:00,000 --> 00:00:01,000\nHei\n\n2\n00:00:01,000 --> 00:00:02,000\nVerden\n' > "$work/nb.srt"
cat > "$work/chapters.txt" <<'CHAPTERS'
;FFMETADATA1
[CHAPTER]
TIMEBASE=1/1000
START=0
END=1000
title=Opening
[CHAPTER]
TIMEBASE=1/1000
START=1000
END=2000
title=Ending
CHAPTERS

# Three chapters for the segmented video.
{ echo ";FFMETADATA1"; for start in 0 7 14; do
    printf '[CHAPTER]\nTIMEBASE=1/1\nSTART=%d\nEND=%d\ntitle=Part %d\n' "$start" "$((start + 6))" "$((start / 7 + 1))"
done; } > "$work/hls_chapters.txt"

video() { echo "testsrc2=s=$1:r=$2:d=2"; }
tone() { echo "sine=f=440:r=48000:d=2"; }

# 1. Movie: H.264 High 23.976 fps + AAC-LC stereo, Nero chapters, movie tags with PNG cover.
ff -f lavfi -i "$(video 320x180 24000/1001)" -f lavfi -i "$(tone)" -i "$work/chapters.txt" \
   -map 0 -map 1 -map_metadata 2 -map_chapters 2 \
   -c:v h264_videotoolbox -profile:v high -b:v 60k -c:a aac -b:a 96k -ac 2 \
   -metadata title=placeholder "$out/movie_h264_aac.mp4"
tag "$out/movie_h264_aac.mp4" <<JSON
[["©nam", "text", "Test Movie"], ["stik", "int", 9, 1], ["©day", "text", "2024-05-01"],
 ["©gen", "text", "Drama"], ["desc", "text", "A short test movie."],
 ["ldes", "text", "A short test movie used by the QuickAV probe tests."],
 ["hdvd", "int", 0, 1], ["covr", "png", "$work/cover.png"]]
JSON

# 2. Untagged 8K HDR10: HEVC Main 10 with PQ / BT.2020 colour, E-AC-3 5.1 in English.
ff -f lavfi -i "color=c=0x204060:s=7680x4320:r=24:d=0.125,format=p010le" -f lavfi -i "$(tone)" \
   -map 0 -map 1 -shortest -c:v hevc_videotoolbox -profile:v main10 -tag:v hvc1 \
   -color_primaries bt2020 -color_trc smpte2084 -colorspace bt2020nc \
   -c:a eac3 -b:a 384k -ac 6 -metadata:s:a:0 language=eng "$out/hdr10_8k_hevc_eac3.mp4"

# 3. ViDL episode (.m4v): H.264 + AAC + two mov_text subtitles, chapters, ViDL tags.
ff -f lavfi -i "$(video 640x360 30)" -f lavfi -i "$(tone)" -i "$work/en.srt" -i "$work/nb.srt" \
   -i "$work/chapters.txt" -map 0 -map 1 -map 2 -map 3 -map_chapters 4 \
   -c:v h264_videotoolbox -profile:v main -b:v 60k -c:a aac -b:a 64k -ac 2 -c:s mov_text \
   -metadata:s:s:0 language=eng -metadata:s:s:0 handler_name=English \
   -metadata:s:s:1 language=nob -metadata:s:s:1 handler_name=Norsk \
   -metadata title=placeholder "$out/vidl_episode.m4v"
tag "$out/vidl_episode.m4v" <<JSON
[["©nam", "text", "Episode title"], ["©ART", "text", "Test Channel"],
 ["aART", "text", "Test Channel"], ["©alb", "text", "Test Channel"],
 ["tvsh", "text", "Test Channel"], ["stik", "int", 10, 1], ["hdvd", "int", 0, 1],
 ["©day", "text", "2025-03-14"], ["©gen", "text", "Science & Technology"],
 ["tves", "int", 268, 4], ["tven", "text", "abc123XYZ_0"], ["tvsn", "int", 1, 4],
 ["tvnn", "text", "youtube"], ["desc", "text", "Short description"],
 ["ldes", "text", "Long description #tag"], ["sdes", "text", "Channel description"],
 ["keyw", "text", "#tag"], ["rtng", "int", 1, 1], ["©grp", "text", "Shorts"],
 ["covr", "jpeg", "$work/cover.jpg"],
 ["----", "freeform", "VIDEO_URL", "https://www.youtube.com/watch?v=abc123XYZ_0"],
 ["----", "freeform", "CHANNEL_URL", "https://www.youtube.com/channel/UC0000000000000000000000"],
 ["----", "freeform", "CHANNEL_ID", "UC0000000000000000000000"],
 ["----", "freeform", "UPLOAD_TIMESTAMP", "2025-03-14T12:00:00+00:00"],
 ["----", "freeform", "EPISODE_ORDER", "channel"]]
JSON

# 4. TV show episode: HEVC Main 8-bit + AAC, season 2 episode 5.
ff -f lavfi -i "$(video 640x360 25)" -f lavfi -i "$(tone)" -map 0 -map 1 \
   -c:v hevc_videotoolbox -profile:v main -tag:v hvc1 -b:v 60k -c:a aac -b:a 64k -ac 2 \
   -metadata title=placeholder "$out/show_episode_hevc.mp4"
tag "$out/show_episode_hevc.mp4" <<JSON
[["©nam", "text", "Pilot, part 2"], ["tvsh", "text", "Test Show"], ["stik", "int", 10, 1],
 ["tvsn", "int", 2, 4], ["tves", "int", 5, 4]]
JSON

# 5. Music: ALAC 24-bit stereo with album tags, ID3 genre number and PNG cover.
ff -f lavfi -i "sine=f=440:r=48000:d=0.5" -c:a alac -ac 2 -sample_fmt s32p -bits_per_raw_sample 24 \
   -metadata title=placeholder "$out/music_alac.m4a"
tag "$out/music_alac.m4a" <<JSON
[["©nam", "text", "Track Three"], ["©ART", "text", "Test Artist"],
 ["aART", "text", "Test Artist"], ["©alb", "text", "Test Album"], ["stik", "int", 1, 1],
 ["trkn", "pair", 3, 12], ["disk", "pair", 1, 2], ["©day", "text", "1999"],
 ["gnre", "u16", 18], ["covr", "png", "$work/cover.png"]]
JSON

# 6. Untagged audio-only codecs: HE-AAC (AudioToolbox), FLAC, Opus, AC-3 5.1.
ff -f lavfi -i "$(tone)" -c:a aac_at -profile:a 4 -b:a 48k -ac 2 "$out/audio_he_aac.m4a"
ff -f lavfi -i "sine=f=440:r=44100:d=0.5" -c:a flac -ac 2 "$out/audio_flac.mp4"
ff -f lavfi -i "$(tone)" -c:a opus -strict -2 -b:a 64k -ac 2 "$out/audio_opus.mp4"
ff -f lavfi -i "sine=f=440:r=48000:d=1" -c:a ac3 -b:a 192k -ac 6 "$out/audio_ac3.mp4"

# 7. Fragmented MP4 (no sample tables in moov).
ff -f lavfi -i "$(video 320x180 30)" -f lavfi -i "$(tone)" -map 0 -map 1 \
   -c:v h264_videotoolbox -b:v 60k -c:a aac -b:a 64k \
   -movflags frag_keyframe+empty_moov+default_base_moof "$out/fragmented.mp4"

# 9. Two audio languages (English, Norwegian) and English subtitles, for audio and
#    subtitle switching in the players. Untagged except for the title.
ff -f lavfi -i "$(video 320x180 24)" -f lavfi -i "$(tone)" -f lavfi -i "sine=f=660:r=48000:d=2" \
   -i "$work/en.srt" -map 0 -map 1 -map 2 -map 3 \
   -c:v h264_videotoolbox -b:v 60k -c:a aac -b:a 64k -ac 2 -c:s mov_text \
   -metadata:s:a:0 language=eng -metadata:s:a:0 handler_name=English \
   -metadata:s:a:1 language=nob -metadata:s:a:1 handler_name=Norsk \
   -metadata:s:s:0 language=eng -metadata:s:s:0 handler_name=English \
   -disposition:a:0 default -disposition:a:1 0 \
   -metadata title="Two Languages" "$out/movie_two_audio.mp4"

# 11. Twelve seconds with a steady tone too faint to hear, for the player tests: long enough to start in the
#     middle, fade in and out, and hear a gap.
ff -f lavfi -i "testsrc2=size=320x180:rate=24:duration=12" -f lavfi -i "sine=f=440:r=48000:d=12,volume=0.008" \
   -c:v h264_videotoolbox -b:v 60k -c:a aac -b:a 64k -ac 2 \
   -metadata title="Playback Clip" "$out/playback_12s.mp4"

# 12. Streaming in segments (HLS): 20 seconds of H.264 with B-frames and a key frame every
#     two seconds, sound in two formats and languages, two subtitle languages with styles
#     and a pause, and chapters. The sound rises all the time, so a test can tell where in
#     it a piece belongs.
sweep() { echo "aevalsrc=0.008*sin(2*PI*($1*t+40*t*t)):s=$3:d=$2"; }
printf '1\n00:00:01,000 --> 00:00:03,000\n<i>Hello</i> & <b>welcome</b>\n\n2\n00:00:05,000 --> 00:00:08,500\nAcross the border\nof two segments\n\n3\n00:00:15,000 --> 00:00:16,000\nBye\n' > "$work/hls_en.srt"
printf '1\n00:00:01,000 --> 00:00:03,000\nVelkommen, kjære\n\n2\n00:00:15,000 --> 00:00:16,000\nHa det så bra\n' > "$work/hls_nb.srt"
ff -f lavfi -i "testsrc2=s=320x180:r=30000/1001:d=20" -f lavfi -i "$(sweep 200 20 48000)" \
   -f lavfi -i "$(sweep 400 20 48000)" -i "$work/hls_en.srt" -i "$work/hls_nb.srt" -i "$work/hls_chapters.txt" \
   -map 0 -map 1 -map 2 -map 1 -map 3 -map 4 -map_chapters 5 \
   -c:v h264_videotoolbox -profile:v high -bf 2 -g 60 -b:v 80k -c:a aac -b:a 32k -ac:a:0 2 -ac:a:1 2 \
   -c:a:2 ac3 -b:a:2 192k -ac:a:2 6 -c:s mov_text \
   -metadata:s:a:0 language=eng -metadata:s:a:0 handler_name=Stereo \
   -metadata:s:a:1 language=nob -metadata:s:a:1 handler_name=Norsk \
   -metadata:s:a:2 language=eng -metadata:s:a:2 handler_name=Surround \
   -metadata:s:s:0 language=eng -metadata:s:s:0 handler_name=English \
   -metadata:s:s:1 language=nob -metadata:s:s:1 handler_name=Norsk \
   -disposition:a:0 default -disposition:a:1 0 -disposition:a:2 0 \
   -metadata title="Segments H.264" "$out/hls_h264.m4v"
# HEVC Main 10: HLG at 60 fps with E-AC-3 5.1, and HDR10 at 23.976 fps with Apple Lossless.
ff -f lavfi -i "testsrc2=s=320x180:r=60:d=14,format=p010le" -f lavfi -i "$(sweep 200 14 48000)" \
   -c:v hevc_videotoolbox -profile:v main10 -tag:v hvc1 -g 120 -b:v 80k \
   -color_primaries bt2020 -color_trc arib-std-b67 -colorspace bt2020nc \
   -c:a eac3 -b:a 192k -ac 6 -metadata title="Segments HLG" "$out/hls_hevc_hlg.mp4"
ff -f lavfi -i "testsrc2=s=320x180:r=24000/1001:d=14,format=p010le" -f lavfi -i "$(sweep 200 14 44100)" \
   -c:v hevc_videotoolbox -profile:v main10 -tag:v hvc1 -g 48 -b:v 80k \
   -color_primaries bt2020 -color_trc smpte2084 -colorspace bt2020nc \
   -c:a alac -ac 1 -metadata title="Segments HDR10" "$out/hls_hevc_hdr10.mp4"
# More than three hours, one picture every five seconds: long enough to be streamed in
# segments without asking for it.
ff -f lavfi -i "color=c=navy:s=320x180:r=1/5:d=11400" -c:v h264_videotoolbox -g 1 -b:v 1k \
   -metadata title="Long Course" "$out/hls_long.mp4"

# 10. AV1 + AAC. The Mac's ffmpeg has no AV1 encoder, so this file is made where one exists
#     (the Alpine VM: `apk add ffmpeg` from community, decision Q-TEST-3); elsewhere the
#     committed file is kept.
if ffmpeg -hide_banner -encoders 2>/dev/null | grep libsvtav1 >/dev/null; then  # not -q: pipefail
    ff -f lavfi -i "$(video 320x180 24)" -f lavfi -i "$(tone)" -map 0 -map 1 \
       -c:v libsvtav1 -preset 12 -crf 50 -pix_fmt yuv420p -c:a aac -b:a 64k -ac 2 \
       -metadata title="AV1 Clip" "$out/av1_aac.mp4"
else
    echo "make.sh: no AV1 encoder here; keeping the committed av1_aac.mp4" >&2
fi

# 8. Not an MP4 at all.
printf 'This is not an MP4 file.\n' > "$out/not_mp4.txt"

ls -l "$out"
