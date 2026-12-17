#!/bin/bash
# Genera una biblioteca sintética para probar contra DoubleMusic: varios códecs,
# portadas y letras en LRC, TTML por palabra y texto plano. Requiere ffmpeg.
set -euo pipefail
cd "${1:?uso: make-test-library.sh <carpeta>}"
mk() { # artista álbum título n códec segundos frecuencia año extensión
  local d="$1/$2" f; mkdir -p "$d"; f="$d/$(printf %02d "$4") $3.$9"
  [ -f "$f" ] && return
  ffmpeg -nostdin -loglevel error -y -f lavfi -i "sine=frequency=$7:duration=$6" \
    -f lavfi -i "sine=frequency=$(( $7 * 3 / 2 )):duration=$6" \
    -filter_complex "[0][1]amerge=inputs=2,tremolo=f=2:d=0.5,afade=t=out:st=$(( $6 - 2 )):d=2,volume=0.4[a]" \
    -map "[a]" -c:a "$5" -metadata title="$3" -metadata artist="$1" -metadata album_artist="$1" \
    -metadata album="$2" -metadata track="$4" -metadata date="$8" "$f"
}
cover() { [ -f "$1/cover.jpg" ] || ffmpeg -nostdin -loglevel error -y -f lavfi \
  -i "gradients=s=800x800:c0=${2}:c1=${3}:x0=0:y0=0:x1=800:y1=800:nb_colors=2:duration=1,format=yuv420p" \
  -frames:v 1 "$1/cover.jpg"; }
mk "Aurora Vale" "Luz de Invierno" "Primera nieve" 1 flac 45 220 2024 flac
mk "Aurora Vale" "Luz de Invierno" "Cristal" 2 flac 40 247 2024 flac
mk "Aurora Vale" "Luz de Invierno" "Ventana al norte" 3 flac 50 262 2024 flac
mk "Los Faros" "Mareas" "Bajamar" 1 libmp3lame 42 196 2022 mp3
mk "Los Faros" "Mareas" "Sal en los ojos" 2 libmp3lame 38 175 2022 mp3
mk "Los Faros" "Mareas" "Rompeolas" 3 libmp3lame 44 208 2022 mp3
mk "Neon Kyoto" "東京の夜" "夜明け" 1 aac 36 330 2025 m4a
mk "Neon Kyoto" "東京の夜" "Tokyo Drift Line" 2 aac 41 294 2025 m4a
mk "Neon Kyoto" "Sencillos" "Pulse" 1 libopus 33 311 2026 opus
mk "Marta Ríos" "Casa Vacía" "Olvidar el mar" 1 alac 39 277 2023 m4a
mk "Marta Ríos" "Casa Vacía" "Lo que queda" 2 pcm_s16le 37 233 2023 wav
cover "Aurora Vale/Luz de Invierno" 0x2b5876 0xc2e9fb
cover "Los Faros/Mareas" 0x0f766e 0xfde68a
cover "Neon Kyoto/東京の夜" 0xdb2777 0x1e1b4b
cover "Neon Kyoto/Sencillos" 0x7c3aed 0x22d3ee
cover "Marta Ríos/Casa Vacía" 0xb45309 0x1c1917
cat > "Aurora Vale/Luz de Invierno/01 Primera nieve.lrc" <<'L'
[00:02.00]Cae la primera nieve sobre el tejado
[00:07.00]y el silencio se queda a vivir aquí
[00:12.00]Enciendo la luz de invierno
[00:17.00]para que vuelvas a encontrar el camino
[00:23.00]Todo lo blanco guarda tu nombre
[00:29.00]todo lo frío me recuerda a ti
[00:35.00]Cae la primera nieve
[00:40.00]y yo sigo aquí
L
cat > "Neon Kyoto/東京の夜/02 Tokyo Drift Line.ttml" <<'L'
<tt xmlns="http://www.w3.org/ns/ttml" xmlns:itunes="http://music.apple.com/lyric-ttml-internal" xmlns:ttm="http://www.w3.org/ns/ttml#metadata" itunes:timing="Word" xml:lang="es"><body><div itunes:songPart="Verse">
<p begin="1.000" end="6.000" itunes:key="L1"><span begin="1.000" end="2.000">Lu</span><span begin="2.000" end="2.500">ces</span> <span begin="2.500" end="4.000">sobre</span> <span begin="4.000" end="6.000">Shibuya</span></p>
<p begin="6.500" end="11.000" itunes:key="L2"><span begin="6.500" end="8.000">nadie</span> <span begin="8.000" end="9.000">sabe</span> <span begin="9.000" end="11.000">adónde</span><span ttm:role="x-bg"><span begin="9.500" end="11.000">(adónde)</span></span></p>
<p begin="12.000" end="17.000" itunes:key="L3"><span begin="12.000" end="13.500">vamos</span> <span begin="13.500" end="15.000">por</span> <span begin="15.000" end="17.000">la línea</span></p>
</div></body></tt>
L
cat > "Marta Ríos/Casa Vacía/01 Olvidar el mar.txt" <<'L'
Olvidar el mar no es tan fácil
cuando la casa huele a sal
Esta letra no tiene marcas de tiempo
y debe mostrarse como texto simple
L
printf '#EXTM3U\nAurora Vale/Luz de Invierno/01 Primera nieve.flac\nLos Faros/Mareas/02 Sal en los ojos.mp3\n' > "Mezcla de prueba.m3u8"
