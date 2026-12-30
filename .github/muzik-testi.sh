#!/bin/bash
# Uzaktan müzik: oynatıcı süreci pencere (ekran) olmadan gerçek bir ses dosyasını çalıyor, duraklatıyor ve
# bitiriyor mu? Çalışan bilgisayarda ses aygıtı gerekmez; süre yine de ilerler.
set -euo pipefail
unset DISPLAY WAYLAND_DISPLAY
exe=${1:-target/debug/kilitx-istemci}
d=$(mktemp -d)
ffmpeg -v error -f lavfi -i "sine=frequency=440:duration=3" "$d/Deneme Marşı.mp3"

oynat() { timeout 40 "$exe" oynatici | tee "$d/cikti"; }
acilis() { printf '{"yol":"%s","ad":"a.mp3","ayar":{"ses":30},"penceresiz":true}\n' "$1"; }

echo "== Sonuna kadar"
{ acilis "$d/Deneme Marşı.mp3"; sleep 15; } | oynat
grep -q '"oynuyor"' "$d/cikti"
tail -1 "$d/cikti" | grep -q '"bitti"'

echo "== Duraklat, sürdür, durdur"
{
  acilis "$d/Deneme Marşı.mp3"; sleep 2
  echo '{"ad":"duraklat"}'; sleep 4
  echo '{"ad":"surdur"}'; sleep 1
  echo '{"ad":"durdur"}'; sleep 1
} | oynat
grep -q '"duraklatildi"' "$d/cikti"
tail -1 "$d/cikti" | grep -q '"durduruldu"'

echo "== Bozuk dosya"
echo bozuk > "$d/bozuk.mp3"
{ acilis "$d/bozuk.mp3"; sleep 3; } | oynat || true
tail -1 "$d/cikti" | grep -q '"hata"'
echo "Tamam"
