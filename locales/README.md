# KilitX çevirileri

KilitX'in arayüzü çok dillidir. Kaynak dil **Türkçe**dir ve koddaki Türkçe metin aynı zamanda
çeviri anahtarıdır (gettext tarzı). Bir metnin çevirisi yoksa Türkçesi gösterilir; yarım kalmış
bir çeviri uygulamayı bozmaz.

| Alan | Kod | Katalog klasörü |
|---|---|---|
| `masaustu` | `common/`, `yonetim/`, `istemci/` (Rust) | `locales/` |
| `mobil` | `mobil/lib/` (Flutter) | `mobil/assets/locales/` |

Her klasörde:

- `<dil>.json`: o dilin çevirileri (`"kaynak metin": "çeviri"`). Yeni dil = yeni dosya.
- Kaynak kataloglar `locales/_kaynak.json` (masaüstü) ve `locales/_kaynak_mobil.json` (mobil): koddan
  **otomatik** üretilir (metin → kullanıldığı `dosya:satır`), elle düzenlenmez.
- `locales/_sozluk.json`: her iki alan için ortak sözlük. Çevrilmeyecek terimler (KilitX, USB…),
  dile göre sabit terim karşılıkları ve üslup notu burada tutulur.

Masaüstü çevirileri derleme sırasında programa gömülür. Mobil çeviriler uygulama varlıkları
(assets) olarak paketlenir.

## Dil seçimi

- **Yönetim paneli:** Ayarlar → Genel → Dil. Seçim öğrenci bilgisayarlarına da gönderilir; kilit
  ekranı ve bildirimler aynı dilde görünür. "Otomatik" seçilirse her bilgisayar kendi işletim
  sisteminin dilini kullanır.
- **`KILITX_DIL` ortam değişkeni** (ör. `KILITX_DIL=en`): otomatik seçimi geçersiz kılar.
- **Mobil:** Hakkında sayfasında **Dil** seçimi. Varsayılan, cihazın dilidir.

## Geliştiriciler: metin yazarken

```rust
use kilitx_common::tr;

ui.button(tr!("💾 Kaydet"));
ui.label(tr!("{n} bilgisayar kilitlendi", n = sayi));      // adlandırılmış yer tutucu
tr!("%{yuzde} tamamlandı", yuzde = format!("{:.1}", v));    // biçimlendirme önceden yapılır
```

```dart
Text(tr('Anahtar ekle'));
Text(tr('{n} bilgisayar kilitlendi', {'n': sayi}));
```

Kurallar:

- **Cümleyi bütün olarak çevirin.** Parçaları ayrı ayrı çevirip birleştirmeyin; her dilin sözcük
  sırası farklıdır. Değişkenler için `{ad}` yer tutucuları kullanın.
- Metin bir **dize sabiti** olmalıdır. Dart'ta `tr()` içinde `$değişken` kullanılmaz.
- `const` bağlamında `tr!` çağrılamaz. Metni `tr_noop!("…")` ile işaretleyin, gösterildiği yerde
  `kilitx_common::i18n::t(..)` ile çevirin.
- Kaydedilen veya ağdan gönderilen veriler, karşılaştırılan dizeler, dosya yolları, komutlar ve
  protokol sabitleri çevrilmez.

Metin ekledikten ya da değiştirdikten sonra:

```sh
python araclar/ceviri.py cikar     # kaynak katalogları günceller (commit'e dahil edin)
python araclar/ceviri.py denetle   # CI de bunu çalıştırır
```

## Yeni dil eklemek

```sh
python araclar/ceviri.py yeni-dil de Deutsch    # locales/de.json ve mobil/assets/locales/de.json
```

Sonra `locales/_sozluk.json` dosyasına o dil için `terimler` ve `uslup` ekleyin. Ardından aşağıdaki
yollardan biriyle çevirin.

## Çevirmek

### 1. Yapay zekâ çevirisi (Claude)

```sh
pip install -r araclar/requirements.txt
export ANTHROPIC_API_KEY=...                       # ya da: ant auth login
python araclar/ceviri.py cevir --dil de --sinir 20 # önce küçük bir deneme
python araclar/ceviri.py cevir --dil de            # eksiklerin hepsi
```

Araç yalnızca **eksik** metinleri gönderir. Her metnin yanında, kullanıldığı dosya ve çevresindeki
kod satırları bağlam olarak gider; böylece düğme, başlık ve mesaj ayrımı doğru yapılır. Sözlük ve
üslup notu her istekte uygulanır.

Yer tutucuları (`{n}`) bozan çeviriler kaydedilmez. Her gruptan sonra dosya kaydedilir; iş yarıda
kalırsa komutu yeniden çalıştırmak yeterlidir. Mevcut çevirileri yenilemek için `--hepsi`
kullanılır.

### 2. Makine çevirisi servisi ya da çevirmen (CSV)

```sh
python araclar/ceviri.py disa-aktar --dil de          # ceviri-de.csv (kaynak, ceviri, yerler)
# ... DeepL / Google Translate / çevirmen "ceviri" sütununu doldurur ...
python araclar/ceviri.py ice-aktar --dil de ceviri-de.csv
```

### 3. Elle

`locales/<dil>.json` dosyasını herhangi bir metin düzenleyiciyle düzenleyin.

Her durumda son adım:

```sh
python araclar/ceviri.py durum     # dil başına çevrilmiş / eksik
python araclar/ceviri.py denetle
```

## Bilinen sınırlar

- Masaüstü arayüzü (egui) sağdan sola yazılan dilleri (Arapça, İbranice) doğru dizemez. Gömülü
  yazı tipleri Latin, Kiril ve Yunan alfabelerini kapsar. Çince, Japonca ve Korece için ek yazı tipi
  gerekir.
- Öğretmenin yazdığı içerikler (duyurular, kilit ekranı mesajı, okul bilgileri) kullanıcı
  verisidir; otomatik çevrilmez.
