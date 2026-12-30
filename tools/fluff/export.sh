set -eu
mkdir -p final
bash build.sh
seq 0 197 | xargs -P 8 -I @ sh -c './film @ 2 1440 1.0 final/$(printf "%03d" @).png 3' 2> shutter.log
bash audio.sh
ffmpeg -v error -y -framerate 30 -i final/%03d.png -i ../../Resources/miss.wav -ar 48000 -filter:v 'scale=out_color_matrix=bt709:out_range=tv,format=yuv420p' -color_primaries bt709 -colorspace bt709 -color_trc bt709 -c:v libx264 -crf 15 -preset fast -movflags +faststart -c:a aac -b:a 128k movie.mp4
ffmpeg -v error -y -i movie.mp4 -filter_complex 'fps=15,scale=540:-1:flags=lanczos,split[orig][copy];[copy]palettegen=max_colors=224:stats_mode=full[p];[orig][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle' -loop 0 watch.gif
ffmpeg -v error -xerror -i movie.mp4 -f null -
ffmpeg -v error -xerror -i watch.gif -f null -
