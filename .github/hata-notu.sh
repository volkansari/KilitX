#!/usr/bin/env bash
# Komutu çalıştırır; başarısız olursa derleyici/test hatalarını tek bir hata notu (annotation)
# olarak yazar. Log dosyalarına erişilemeyen ağlardan da GitHub API ile okunabilsin diye.
# Kullanım: bash .github/hata-notu.sh "<başlık>" <komut> [argümanlar...]
title=$1
shift
set -o pipefail
export CARGO_TERM_COLOR=never
if "$@" 2>&1 | tee ci.log; then
    exit 0
fi
msg=$(grep -E -A7 '^(error|warning: unused [^f])|panicked at|^failures:|^test .* FAILED|cannot find|^E: |BAŞARISIZ' ci.log | head -110)
# Hata derleyiciden gelmemiş olabilir: son satırlar her zaman eklenir.
msg=$(printf '%s\n--- son satırlar ---\n%s' "$msg" "$(grep -v '^[[:space:]]*$' ci.log | tail -40 | cut -c1-300)")
msg=$(printf '%s\n' "$msg" | sed 's/%/%25/g; s/\r//g' | awk '{printf "%s%%0A", $0}')
echo "::error title=$title::$msg"
exit 1
