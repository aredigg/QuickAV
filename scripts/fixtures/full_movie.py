#!/usr/bin/env python3
"""Make a 90-second movie with as much metadata as a real one, for the apps' UI tests.

Usage: full_movie.py WORK_DIRECTORY OUTPUT.m4v

Chapters, a poster, long descriptions, a cast and crew, three audio and ten subtitle
languages. Needs ffmpeg with VideoToolbox (macOS). Run with `python3 -I`.
"""

import json
import pathlib
import plistlib
import subprocess
import sys

AUDIO = ["eng", "nob", "deu"]
SUBTITLES = ["eng", "nob", "swe", "dan", "fin", "deu", "fra", "spa", "ita", "nld"]
SENTENCE = "A longer text, as real files have them, that takes several lines on a page. "


def run(*arguments: str) -> None:
    """Run ffmpeg quietly, overwriting outputs."""
    subprocess.run(["ffmpeg", "-v", "error", "-y", *arguments], check=True)


def main() -> None:
    """Write the movie named on the command line."""
    work, out = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
    poster, srt, chapters = work / "poster.jpg", work / "full.srt", work / "full.txt"
    run("-f", "lavfi", "-i", "testsrc2=s=1000x1500", "-frames:v", "1", str(poster))
    srt.write_text("1\n00:00:00,000 --> 00:01:20,000\nHello\n")
    lines = [";FFMETADATA1"]
    for index in range(12):
        lines += ["[CHAPTER]", "TIMEBASE=1/1", f"START={index * 7}", f"END={index * 7 + 7}",
                  f"title=Chapter {index + 1}: a title of some length"]
    chapters.write_text("\n".join(lines) + "\n")

    inputs = ["-f", "lavfi", "-i", "testsrc2=size=640x360:rate=24",
              "-f", "lavfi", "-i", "sine=frequency=440,volume=0.008", "-i", str(srt), "-i", str(chapters)]
    maps = ["-map", "0"] + ["-map", "1"] * len(AUDIO) + ["-map", "2"] * len(SUBTITLES)
    languages = []
    for kind, codes in (("a", AUDIO), ("s", SUBTITLES)):
        for index, code in enumerate(codes):
            languages += [f"-metadata:s:{kind}:{index}", f"language={code}"]
    run(*inputs, *maps, *languages, "-map_chapters", "3", "-t", "90",
        "-c:v", "h264_videotoolbox", "-b:v", "200k", "-c:a", "aac", "-b:a", "32k", "-c:s", "mov_text",
        "-metadata", "title=placeholder", str(out))

    people = {
        "cast": [{"name": f"Actor Number {index}"} for index in range(1, 21)],
        "directors": [{"name": "A Director"}],
        "screenwriters": [{"name": "First Writer"}, {"name": "Second Writer"}],
        "producers": [{"name": "A Producer"}],
    }
    tags = [
        ["©nam", "text", "Full Movie"], ["stik", "int", 9, 1], ["©day", "text", "2024-05-01"],
        ["©gen", "text", "Science Fiction"], ["desc", "text", SENTENCE], ["ldes", "text", SENTENCE * 12],
        ["tvnn", "text", "A Network"], ["hdvd", "int", 2, 1], ["covr", "jpeg", str(poster)],
        ["----", "freeform", "iTunMOVI", plistlib.dumps(people).decode()],
    ]
    spec = work / "full.json"
    spec.write_text(json.dumps(tags))
    subprocess.run([sys.executable, "-I", str(pathlib.Path(__file__).with_name("tag.py")), str(out), str(spec)], check=True)


if __name__ == "__main__":
    main()
