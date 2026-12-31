#!/bin/bash
# Silent test videos for check_video.py: two seconds each of red, green and blue with a white arrow. tools/make_videos.sh <folder>
mkdir -p "$1"; cd "$1" || exit 1
python - <<'P'
from PIL import Image, ImageDraw
for n, c in enumerate(["red", "green", "blue"]):
    w, h = 1280, 720; i = Image.new("RGB", (w, h), c); g = ImageDraw.Draw(i)
    g.polygon([(w//2, h//10), (w*4//5, h//2), (w//5, h//2)], fill="white"); g.rectangle((w*2//5, h//2, w*3//5, h*9//10), fill="white"); i.save(f"f{n}.png")
P
F="ffmpeg -v error -y"; I="-loop 1 -t 2 -framerate 30 -i"; B="b clip #1 50%.mp4"
$F $I f0.png $I f1.png $I f2.png -f lavfi -i anullsrc=r=48000:cl=stereo -filter_complex "[0][1][2]concat=n=3:v=1[v]" -map "[v]" -map 3:a -t 6 -c:v libx264 -preset veryfast -g 15 -pix_fmt yuv420p -c:a aac "$B"
$F -i "$B" -c copy c.mkv; $F -i "$B" -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -b:v 1M -c:a libopus d.webm; $F -display_rotation 90 -i "$B" -c copy e-turned.mp4
$F -i "$B" -c:v libx265 -preset ultrafast -tag:v hvc1 -c:a copy -x265-params log-level=error f-hevc.mov; $F -i "$B" -c:v wmv2 -b:v 2M -c:a wmav2 g.wmv; head -c 40000 "$B" > h-cut.mp4; rm f?.png
