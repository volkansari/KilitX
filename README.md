<img src="assets/ikon/kilitx-128.png" width="96" align="right" alt="KilitX simgesi">

# KilitX — Bilgisayar Laboratuvarı Kontrol Sistemi (Rust)

Okul bilgisayar laboratuvarları ve akıllı tahtalar için kilit ve uzaktan yönetim sistemi.

> **İsim değişikliği:** Projenin adı **Lab Kilit** iken **KilitX** olarak değiştirildi. Amaç, uygulamayı yalnızca okul laboratuvarlarıyla sınırlı kalmayan, daha global ve geniş kullanıma uygun bir ürün hâline getirmektir. 1.21 ile kurulum dosyaları, program klasörü, servis ve ayar klasörleri de `KilitX` / `kilitx` adını aldı; eski kurulumlar güncellenince ayarları ve anahtarlarıyla birlikte yeni adlara taşınır. Windows kurulumu, 1.20 ve öncesinin güncelleme bulabilmesi için `LabKilit-Setup-…` adıyla da yayımlanır (içerik aynıdır).
İki programdan oluşur:

| Program | Nerede çalışır | Görevi |
|---|---|---|
| `kilitx-yonetim` | Öğretmen / yönetim bilgisayarı | Bilgisayarları listeler, kilitler, açar, mesaj, dosya ve komut gönderir; anahtar, duyuru, bildirim ve ayarları yönetir |
| `kilitx-istemci` | Her öğrenci bilgisayarı | Arka planda çalışır; kilit ekranını gösterir, komutları uygular, gönderilen dosyaları alır |

Tanıtım sitesi: <https://volkansari.github.io/KilitX/>

## Ekran görüntüleri

<table>
<tr>
<td width="50%"><img src="docs/img/yonetim-ana-ekran.png" alt="Yönetim paneli ana ekranı"><br><b>Yönetim paneli:</b> araç çubuğu, toplu işlemler ve canlı ekran önizlemeli bilgisayar kartları. Karta çift tıklayınca uzak masaüstü açılır.</td>
<td width="50%"><img src="docs/img/kilit-ekrani.png" alt="Öğrenci bilgisayarındaki kilit ekranı"><br><b>Kilit ekranı:</b> saat, ders durumu ve ekran çözünürlüğüne göre ölçeklenen biçimli duyurular; altta <b>Kilidi Aç</b> düğmesi.</td>
</tr>
<tr>
<td><img src="docs/img/kilit-ekrani-kilidi-ac.png" alt="Kilidi Aç paneli: noktalı kod, rakam tuş takımı ve tahta QR kodu"><br><b>Kilidi Aç paneli:</b> öğretmen 5 haneli kodu dokunarak ya da klavyeyle girer; sağdaki tahta QR kodu telefonla okutulur.</td>
<td><img src="docs/img/duyuru-editoru.png" alt="Duyuru ekleme penceresi ve kilit ekranı önizlemesi"><br><b>Biçimli duyurular:</b> görsel editörde hazırlanan duyurunun öğrenci bilgisayarında nasıl görüneceği kaydetmeden önce görülür; her duyurunun kendi gösterim süresi vardır.</td>
</tr>
<tr>
<td colspan="2"><img src="docs/img/duyuru-sirasi.png" alt="Duyurular ve Sıra listesi"><br><b>Duyuru sırası:</b> duyurular ⬆ ⬇ ile sıralanır, süreleri ve yayın durumları görünür; ✏ Düzenle biçimi koruyarak yeniden açar.</td>
</tr>
<tr>
<td><img src="docs/img/toplu-ogretmen-ekleme.png" alt="Excel'den toplu öğretmen ekleme"><br><b>Excel'den toplu ekleme:</b> öğretmen listesi Excel ya da CSV'den okunur; anahtarı olanlar ve listede tekrar edenler işaretlenir.</td>
<td><img src="docs/img/qr-kod-ogretmen-adi.png" alt="Mobil anahtar QR kodu, altında öğretmenin adı"><br><b>Mobil anahtar QR kodu:</b> altında öğretmenin adı yazar; tüm QR kodlar öğretmen adlarıyla tek ZIP olarak indirilir.</td>
</tr>
<tr>
<td colspan="2"><img src="docs/img/uzak-masaustu.jpg" alt="Uzak masaüstü penceresinde Pardus tahta"><br><b>Uzak masaüstü:</b> öğrenci ekranını izleyin, fare ve klavyeyle kontrol edin.</td>
</tr>
<tr>
<td><img src="docs/img/kilit-acik-ders-sayaci.jpg" alt="Kilidi açılmış Pardus masaüstü; sağ üstte ders sayacı"><br><b>Kilit açıldıktan sonra:</b> sağ üstte dersin bitimine kalan süre görünür.</td>
<td><img src="docs/img/kilit-ekrani-medya-gosterisi.jpg" alt="Kilitli bilgisayarda tam ekran resim"><br><b>Kilit ekranı medyası:</b> kilitliyken resim, video ve duyurular sırayla tam ekran döner.</td>
</tr>
<tr>
<td colspan="2"><img src="docs/img/google-drive-paylasimi.png" alt="Google Drive Paylaşımı penceresi"><br><b>Google Drive paylaşımı:</b> okulun Google hesabını bağlayın, sınıf klasörlerini oluşturun, öğretmenlere yükleme yetkisi verin. Yüklenen dosyalar o sınıfın bilgisayarlarına kendiliğinden iner.</td>
</tr>
<tr>
<td><img src="docs/img/kontrol.png" alt="Kontrol penceresi"><br><b>Kontrol:</b> kilitleme, mesaj, program açma, güç komutları, uzak masaüstü ve olay günlüğü.</td>
<td><img src="docs/img/bildirim.png" alt="Öğrenci bilgisayarında bildirim"><br><b>Bildirim:</b> "Okudum, onaylıyorum" ile kimin okuduğu panele bildirilir.</td>
</tr>
<tr>
<td><img src="docs/img/dosya-transferi.png" alt="Dosya Transferi penceresi"><br><b>Dosya transferi:</b> seçili bilgisayarlara, bir gruba ya da herkese dosya gönderin. Öğrenci bilgisayarlarından dosya alınmaz.</td>
<td><img src="docs/img/istemci-penceresi.png" alt="Öğrenci bilgisayarındaki KilitX penceresi: Kilitle ve Dosyalar" width="420"><br><b>Öğrenci bilgisayarı:</b> KilitX bildirim alanında çalışır. <b>Kilitle</b> bilgisayarı sormadan kilitler, <b>Dosyalar</b> gelen dosyaların klasörünü açar.</td>
</tr>
<tr>
<td><img src="docs/img/istemci-guncelleme.png" alt="Öğrenci Bilgisayarlarını Güncelle penceresi"><br><b>Uzaktan güncelleme:</b> öğrenci bilgisayarlarını tek tıkla panelin sürümüne yükseltin.</td>
<td><img src="docs/img/kilit-ekrani-medya.png" alt="Kilit Ekranı Medyası penceresi"><br><b>Kilit ekranı medyası:</b> kilitliyken sırayla gösterilecek resim ve videoları seçin.</td>
</tr>
</table>

## Özellikler

**Yönetim paneli (araç çubuğu)**
- **Anahtarlar:** Öğretmene **mobil anahtar** (telefondaki uygulamanın 5 haneli kod ürettiği şifre) veya **USB anahtar** oluşturma (USB belleğe `kilitx.key` yazılır; eski istemciler için aynı içerik `lab-kilit.key` adıyla da yazılır), kayıtlı anahtarları listeleme ve silme.
- **Okul Bilgileri:** Okul adı, il, ilçe, adres, telefon, faks. **Ders Saatleri** sekmesinde ders programı (otomatik oluşturucu: ilk ders, ders süresi, teneffüs, öğle arası). Haftanın her günü için ayrı ders saatleri tanımlanabilir (ör. cuma kısa program); kendi saati olmayan günlerde genel program geçerlidir, boş liste o gün ders yok demektir.
- **Duyurular:** Başlık, başlangıç tarihi ve saati, bitiş tarihi, sınıf seçimi, gösterim süresi (3 sn – 10 dk) ve **biçimli içerik**. İçerik, tarayıcıda açılan Türkçe **görsel editörde** hazırlanır: başlıklar, yazı tipi ve boyutu, kalın / italik / altı çizili / üstü çizili, yazı ve arka plan rengi, hizalama, madde ve numaralı listeler, tablolar, resimler (dosyadan, yapıştırarak ya da sürükleyerek), bağlantılar, geri al / yinele, HTML kaynağı, tam ekran ve önizleme. Panelde kaydetmeden önce duyurunun öğrenci bilgisayarında nasıl görüneceği önizlenir. Duyurular listede ⬆ ⬇ ile sıralanır, **✏ Düzenle** ile biçim kaybolmadan yeniden açılır. Bkz. [Kilit ekranı yayın döngüsü](#kilit-ekranı-yayın-döngüsü).
- **Bildirimler:** Kilidi açık bilgisayarlarda açılan pencere. Boyut (800x600 / 1024x768 / tam ekran) seçilebilir. "Öğretmen onaylasın" seçeneğiyle onaylayanlar panelde listelenir.
- **Medya:** Kilit ekranında tam ekran **resim ve video gösterisi** (dijital pano). PNG, JPG, hareketli GIF, BMP, WEBP ve MP4, WEBM, MKV, AVI, MOV, WMV, MPG desteklenir. Her öğe için sınıf seçilebilir, resimlerin ekranda kalma süresi ayarlanır, sıra değiştirilebilir. Bkz. [Kilit ekranında resim ve video](#kilit-ekranında-resim-ve-video).
- **Ayarlar:**
  - *Genel:* X dakika anahtar kullanılmazsa kapanma, günde 3 otomatik kapanma saati, **günün son dersi bitince (isteğe bağlı birkaç dakika sonra) kapanma** (öğrenci bilgisayarı kendi ders programıyla, yönetim bağlantısı olmadan da uygular), açılışta kilitli başlama, ders bitiminde (teneffüste) otomatik kilitleme, USB çıkarılınca kilitleme, kilitliyken Görev Yöneticisini engelleme, gelen dosyaların konacağı klasörün adı (varsayılan `KilitX`).
  - *🖥 Bilgisayarlar:* Bilgisayarların listesi; her biri için **açılışta kilitli ya da kilitsiz** açılma (varsayılan: genel ayar, o da kilitli), otomatik oturum hesabı, **kapalıyken otomatik uyandırma** (panel açılınca), ad, grup, ders bitiminde ve USB çıkarılınca kilitleme, Görev Yöneticisi, ses, zil, ders sayacı, kilit ekranı medyası, kendiliğinden kapanmama ve kurulu [eklentilerin](#eklenti-klasörü-istemci) çalışıp çalışmaması. Birden çok bilgisayar seçilip birlikte değiştirilebilir. "Genel ayar" seçili olanlar *Genel* sekmesini izler. Kapalı bilgisayara ayar, açılıp panele bağlanınca ulaşır; kilitli / kilitsiz açılma sonraki açılıştan itibaren uygulanır. Eski istemcilerde de çalışır.
  - *Kilit Ekranı:* Mesaj, arka plan rengi, saat, ders durumu ve duyuru gösterimi (önizlemeli).
  - *Engellenenler:* Çalışması yasaklanan programlar (ör. `steam.exe`). İstemciler bu programları 3 saniyede bir kontrol edip kapatır.
  - *Gruplar:* Sınıflar (10-A, 11-B…). Duyuru, bildirim ve komutlar gruba hedeflenebilir.
  - *Ağ:* IP adresi, kullanılan portlar, laboratuvar anahtarı.
- **Hepsini Kilitle:** Tek tıkla tüm laboratuvarı kilitler.
- **Hepsini Uyandır:** Kapalı bilgisayarları **Wake on LAN / Wake on WLAN** ile açar. Seçili bilgisayarlar için **⏰ Uyandır** düğmesi ve sağ tık menüsü de vardır (bkz. [Bilgisayarları uzaktan açma](#bilgisayarları-uzaktan-açma-wake-on-lan--wlan)).
- **Kontrol:** Seçili bilgisayarlar, tüm çevrimiçi bilgisayarlar veya bir grup için kilitleme ve açma, mesaj gönderme, program veya web sayfası açma, kapatma, yeniden başlatma, oturum kapatma. Olay günlüğü de bu pencerededir.
- **Uzak Masaüstü:** Bir bilgisayar kartına çift tıklayınca (veya sağ tık menüsünden ya da Kontrol penceresinden) öğrenci ekranı açılır. **Fare ve klavye ile kontrol** edilebilir: tıklama, sürükleme, tekerlek, kısayollar (Ctrl+C, Alt+Tab, Başlat tuşu düğmeleri) ve Türkçe karakterler dahil yazı. FPS 1–15 arası ayarlanır. Windows ve Linux X11 desteklenir; Wayland oturumunda ekran izlenemez ve kontrol edilemez (bkz. X11 önerisi). Ctrl+Alt+Del uzaktan gönderilemez. 1.6 öncesi istemciler yalnızca izlenir.
- **Transfer:** Öğretmenden öğrencilere dosya gönderimi (çoklu dosya, sürükle-bırak, ilerleme çubuğu). Öğrenci bilgisayarlarından dosya **alınmaz**: zararlı yazılım bu yolla öğretmen bilgisayarına taşınamaz.
- **🎵 Oynat:** Seçili bilgisayarlarda, bir grupta ya da tüm açık bilgisayarlarda müzik ve video oynatır. Listeye eklenen dosyalar kopyalanmaz; bilgisayarlar yerel ağdan indirir. Ayarlar: video tam ekran ya da pencerede, ses düzeyi, bitince baştan başlama, öğrencinin kapatabilmesi, herkes dosyayı indirince **hep birlikte başlama**. Oynarken duraklatma, sarma, ses ve tam ekran değiştirilebilir; her bilgisayarın durumu pencerede görünür. Yalnızca kilidi açık bilgisayarlarda oynar, bilgisayar kilitlenince durur. ffmpeg gerekir (bkz. **ffmpeg** notu).
- **Güncelle:** Öğrenci bilgisayarlarını panelin sürümüne uzaktan günceller (bkz. [Öğrenci bilgisayarlarını uzaktan güncelleme](#öğrenci-bilgisayarlarını-uzaktan-güncelleme)).
- **Eklentiler (🧩):** İsteğe bağlı eklentileri bu bilgisayara ve seçilen öğrenci bilgisayarlarına kurar, günceller, ayarlar ve kaldırır (bkz. [Eklentiler](#eklentiler)). Kullanılmayan eklenti hiçbir bilgisayara kurulmaz.
- **Pano ekranları:** Bir eklentiyle tam ekran reklam / duyuru gösteren bilgisayarlar (kiosk) ana ekranda ayrı bir **📺 Pano ekranları** bölümünde görünür. "Tümünü Seç" ve "Hepsini Kilitle" bu ekranlara dokunmaz.
- **Drive:** Google Drive ile ortak paylaşım. Öğretmenlerin Drive'daki sınıf klasörlerine yüklediği dosyalar öğrenci bilgisayarlarına otomatik gelir (bkz. [Google Drive paylaşımı](#google-drive-paylaşımı)).
- **Bilgisayar kartları:** Yeşil kart açık, kırmızı kart kilitli, gri kart çevrimdışı bilgisayarı gösterir. Kartlarda **öğrenci ekranlarının canlı önizlemesi** görünür (birkaç saniyede bir yenilenir; listenin üstündeki "🖼 Ekran önizlemesi" kutusuyla kapatılır). Kilidi kimin açtığı kartta yazar. Kartlara tıklayarak seçim yapılır; sağ tık menüsünden kilitle, aç, mesaj, dosya, grup ata, **adını değiştir** ve güç komutlarına ulaşılır. **Adını Değiştir** bilgisayara KilitX'te görünecek bir ad verir (ör. "Tahta 10-A"); ad panelde, kilit ekranında, tahta QR kodunda ve mobil uygulamada görünür, boş bırakılırsa bilgisayarın kendi adına döner. Windows / Linux sistem adı değişmez. Öğrenci bilgisayarı 1.11 veya sonrası olmalıdır; eski sürümlerde ad yalnızca panelde değişir. Alt çubukta grup filtresi vardır.

**İstemci**
- Tam ekran, her zaman üstte kalan **kilit ekranı:** okul adı, saat, Türkçe tarih, "3. Ders — dersin bitimine 12:34" ya da "Teneffüs — 4. derse 05:12" bilgisi, biçimli duyurular ve ekranın altında **🔒 Kilidi Aç** düğmesi. Kilidi Aç panelinin sağındaki **tahta QR kodu** telefonla okutulunca telefon kilit kodunu gösterir ve tahtanın sınıfı seçili olarak dosya gönderir (bkz. [Tahtayı okutma ve dosya gönderme](#tahtayı-okutma-ve-dosya-gönderme)).
- **Kilit açma:** Kod alanı ekranda sürekli durmaz. **Kilidi Aç** düğmesine basılınca (ya da dokununca) ortada bir panel açılır: noktalarla gösterilen 5 haneli kod, büyük 0–9 rakam tuşları, ⌫ (sil), C (temizle), **Onayla** ve ✕ kapat. Akıllı tahtada parmakla, bilgisayarda fareyle ya da fiziksel klavyeyle (rakamlar, Backspace, Enter, Esc) kullanılır; panel kapalıyken bir rakama basmak da paneli açar. Hatalı kodda panelde uyarı görünür. Panel kapatılınca girilen kod silinir; 60 saniye işlem yapılmazsa kendiliğinden kapanır. Sistemin ekran klavyesine gerek kalmaz.
- Kilit ekranı medyayı ve duyuruları **yayın döngüsünde** gösterir (bkz. [Kilit ekranı yayın döngüsü](#kilit-ekranı-yayın-döngüsü)). Gösterilecek bir şey yoksa saat ve "Bu bilgisayar kilitli" bilgi ekranı görünür.
- **Ders zilleri:** Üç zil ayrı ayrı açılır: **öğrenci giriş** (dersten 1–60 dakika önce; varsayılan 2), **öğretmen giriş** (ders başlarken) ve **ders bitiş**. Her birinin melodisi seçilir (istenirse **her ders için ayrı ayrı**): altı hazır melodi ya da panele yüklenen MP3 / WAV dosyası (en fazla 20 MB, en çok 3 dakikası çalar). İstemciler ayarı ve dosyaları panelden kendiliğinden alır, zilleri panel kapalıyken de çalar; dosya henüz inmediyse klasik zil çalar. Aynı dakikaya iki zil düşerse yalnızca biri çalar (önce ders bitiş, sonra öğretmen giriş). Ayarlar > Genel > "Ders Zilleri ve Sayaç" bölümünden ya da telefondaki yönetici ekranından ayarlanır; dosya yalnızca panelden yüklenir. **Bilgisayara özel zil:** Ayarlar > 🖥 Bilgisayarlar sekmesinde bilgisayar seçilince zillerin hepsi (çalıp çalmayacağı, melodisi, öğrenci girişinin dakikası, her dersin üç melodisi) o bilgisayar için ayrıca ayarlanır; seçilmeyenlerde genel zil çalar. Sıra: bilgisayarın o derse özel melodisi, bilgisayarın zil melodisi, genel ayarda derse özel melodi, genel zil melodisi. Derse özel melodiler 1.43 ve sonrası istemcilerde çalar; daha eski istemci zilin kendi melodisini çalar. Konsolda `zil` komutu ve paneldeki düğme ders bitiş zilinin melodisini hemen çalar. MP3 için Linux'ta `ffmpeg` gerekir.
- **Uyku ve ekran koruyucu:** İstemci kurulurken (ve güncellenirken) bilgisayarın uyku ve hazırda bekletme süreleri kapatılır; ekran koruyucu ve ondan dönüşte şifre sorulması her kullanıcının oturumunda kapatılır. Böylece boşta kalan bilgisayar Windows'un oturum açma ekranına düşmez ve ziller çalar. Bilgisayar artık boşta kalınca Windows tarafından kilitlenmez; kilitleme KilitX'indir. İstemci kaldırılınca bu ayarlar geri alınmaz.
- **Ders sayacı:** Kilit açıkken ekranın sağ üst köşesinde dersin bitimine (teneffüste sonraki derse) kalan süreyi gösteren küçük, her zaman üstte, sürüklenebilir bir pencere. Son 5 dakikada turuncuya döner.
- **Müzik ve video oynatma:** Panelden ya da telefondan gönderilen dosyayı kilit açıkken oynatır. Ses için Linux'ta `pacat` (`pulseaudio-utils`) ya da `aplay` kullanılır. İndirilen dosyalar en fazla 2 GB'lık önbellekte tutulur.
- **Çevrimdışı çalışma:** Ders saatleri, ayarlar, duyurular, bildirimler ve kilit ekranı medyası bilgisayarda saklanır. Ders bitiminde kilitleme, zil, zamanlanmış kapanma ve kilit ekranı, yönetim paneli kapalıyken de son alınan ayarlarla çalışır. Kilidi açacak bir yol yoksa (çevrimdışı mobil kod ya da USB anahtar) ders bitiminde kilitlenmez; panel ya da servis yanıt verince kilitlenir.
- Kilit, öğretmenin telefonundaki **KilitX Mobil** uygulamasının ürettiği **5 haneli kodla**, **USB anahtar** takılarak veya yönetim panelinden açılır. Şifreyle giriş yoktur. 5 hatalı denemeden sonra 30 saniye bekletilir; yönetim bilgisayarı da bir bilgisayardan dakikada en fazla 5 hatalı kod kabul eder.
- Windows'ta kilitliyken Win tuşu, Alt+Tab, Alt+F4, Alt+Esc ve Ctrl+Esc engellenir; Görev Yöneticisi kapatılır. Kilit ekranı zorla kapatılırsa ajan 2 saniye içinde yeniden açar.
- Sunucuya ulaşılamasa da son alınan anahtarlarla çevrimdışı açılabilir: USB anahtarla ve **mobil kodla**. Mobil kod anahtarları öğrenci bilgisayarında yalnızca KilitX servisinin okuyabildiği bir klasörde saklanır (bkz. [KilitX servisi](#kilitx-servisi-öğrenci-bilgisayarı)).
- **Gelen dosyalar:** Öğretmenin gönderdiği dosyalar `~/KilitX/Gelen`, sınıfın Drive klasöründen ya da telefondan gelenler `~/KilitX/Drive` klasörüne kaydedilir ve bildirim gösterilir. (1.19 ve öncesinin `~/LabKilit` klasörü içindekilerle birlikte `~/KilitX` adına taşınır.) Öğrenci bilgisayarından öğretmene ya da başka bir bilgisayara dosya gönderilemez; panel gönderilen dosyayı diske yazmadan reddeder.
- **Bildirim alanından kullanım:** İstemcinin pencereleri görev çubuğunda görünmez; program [bildirim alanındaki simgesinden](#bildirim-alanı-simgesi-windows-ve-linux) kullanılır. "KilitX" kısayolu **🔒 Kilitle** ve **📂 Dosyalar** düğmeleri olan küçük bir pencere açar.
- Sunucu ağda **otomatik bulunur**; adres girmek gerekmez. Önce UDP yayınıyla kendi ağına ve son bulunan sunucuya sorar. Bulamazsa diğer IP gruplarını da tarar (ör. istemci 10.0.0.2, panel 192.168.7.252): kendi /16 aralığı ve 192.168.0.0/16, 172.16.0.0/16, 10.0.0.0/16 ağları, saniyede en fazla 5000 istekle, en sık 10 dakikada bir. Bulunan adres saklanır, sonraki açılışta önce ona sorulur. Panel bu aralıkların dışındaysa (ör. 10.20.x.x) sunucu adresini kurulumda yazın.

## Derleme

Gerekenler: [Rust](https://rustup.rs) 1.87 veya üzeri.

```bash
cargo build --release
```

Çıktılar `target/release/` altında oluşur: `kilitx-yonetim(.exe)` ve `kilitx-istemci(.exe)`.

- **Windows:** Ek bir şey gerekmez (MSVC araç zinciri). Release derlemesinde konsol penceresi açılmaz.
- **Linux:** Grafik arayüz için X11/Wayland ve OpenGL kütüphaneleri gerekir (masaüstü dağıtımlarında hazır gelir).

## Kurulum

### Kurulum programı (Windows, önerilen)

Her sürümde 64 bit Windows için `KilitX-Setup-<sürüm>-x64.exe`, 32 bit Windows için `KilitX-Setup-<sürüm>-x86.exe` yayımlanır (zip olarak da: `kilitx-windows-x64.zip` / `kilitx-windows-x86.zip`). Kurulum sırasında bilgisayar türü seçilir:

| Kurulum türü | Kurulanlar |
|---|---|
| Öğretmen / yönetim bilgisayarı | `kilitx-yonetim`, başlat menüsü ve masaüstü kısayolu, güvenlik duvarı kuralları (TCP 7877, 7878, 7883, UDP 7879; 7883: Android eklenti uygulamasının indirme adresi) |
| Öğrenci bilgisayarı | `kilitx-istemci`, **tüm kullanıcılar için** oturum açılışında otomatik başlatma, "KilitX" kısayolu, güvenlik duvarı kuralı (TCP 7880) |
| Tam kurulum | İkisi birden |

Öğrenci kurulumunda yönetim bilgisayarının adresi ve grup (sınıf) sorulur. Adres boş bırakılırsa istemci sunucuyu ağda kendisi bulur.
**Bilgisayarın adı** da (ör. `Tahta 10-A`) kurulumda sorulur: kilit ekranında ve panelde bu adla görünür, panelde daha önce verilmiş adın yerine geçer. Boş bırakılırsa ad değişmez. Sonradan panelden yine değiştirilebilir. Seçenekle vermek için Windows'ta `/AD="Tahta 10-A"`, Linux'ta `--ad "Tahta 10-A"`. Sessiz kurulumda ad, otomatik açılacak hesapla birlikte bir pencerede (masaüstü yoksa konsolda) sorulur; hesap seçenekle verildiyse (ya da otomatik giriş kapatıldıysa) ad da sorulmaz.
Bu ayarlar program klasöründeki `kurulum.json` dosyasına yazılır. Bu klasöre yalnızca yönetici yazabildiği için öğrenciler ayarları değiştiremez.
Kaldırma işlemi güvenlik duvarı kurallarını ve otomatik başlatmayı da temizler.

**Sessiz kurulum** (çok sayıda bilgisayar için; yalnızca bilgisayarın adı ve hangi kullanıcıyla otomatik açılacağı sorulur, bkz. [Otomatik giriş](#otomatik-giriş-öğrenci-bilgisayarı-şifre-sormadan-açılır)):
```bat
KilitX-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /COMPONENTS=istemci /SUNUCU=192.168.1.10 /GRUP=10-A
KilitX-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /COMPONENTS=yonetim
```

**Kurulum programını kendiniz derlemek için:** [Inno Setup 6.3+](https://jrsoftware.org/isinfo.php) kurun ve şu komutları çalıştırın:
```bat
cargo build --release --workspace
iscc /DAppVersion=1.0.0 installer\kilitx.iss
```
Çıktı `dist\KilitX-Setup-1.0.0-x64.exe` olur. 32 bit için önce `cargo build --release --workspace --target i686-pc-windows-msvc`, sonra `iscc /DAppVersion=1.0.0 /DArch=x86 /DBinDir=..\target\i686-pc-windows-msvc\release installer\kilitx.iss` çalıştırılır (çıktı: `KilitX-Setup-1.0.0-x86.exe`). GitHub Actions bu adımı her `v*` etiketinde otomatik yapar.

### Yönetim panelinden öğrenci kurulum paketi

Yönetim panelindeki **📦 Kurulum** düğmesi, öğrenci bilgisayarlarına USB bellekle taşınabilecek bir klasör hazırlar. Önce öğrenci bilgisayarlarının **işletim sistemi** seçilir: Windows 64/32 bit, Linux 64 bit (Ubuntu 24.04, Debian 13 ve sonrası), Linux 32 bit, Pardus 23 / Debian 12.

- **Panelle aynı işletim sistemi:** `kilitx-istemci.exe`, seçilen sunucu adresi ve grupla `kurulum.json`, `anahtarlar.lkp` (şifreli), `kur.bat` / `kaldir.bat` (Linux'ta `kur.sh` / `kaldir.sh`) ve `BENIOKU.txt`. İnternet gerekmez.
- **Başka işletim sistemi** (ör. Windows panelden Pardus tahtalar için): panelin sürümündeki resmi kurulum programı (`KilitX-Setup-….exe` ya da `.run`) GitHub'dan indirilir ve imzalı SHA-256 listesiyle doğrulanır. Pakete kurulum programı, `anahtarlar.lkp`, `kurulum.json`, onu sessiz kurulumla çalıştıran `kur.bat` / `kur.sh` ve `kaldir.bat` / `kaldir.sh` konur. İndirilen dosya saklanır; aynı sürüm bir daha indirilmez.

Öğrenci bilgisayarında `kur.bat` yönetici olarak çalıştırılınca programı `C:\Program Files\KilitX` klasörüne kurar. Ayrıca KilitX servisini, güvenlik duvarı kuralını, tüm kullanıcılar için otomatik başlatmayı ve masaüstü kısayolunu ekler. Linux'ta `sudo sh kur.sh` KilitX servisini de kurar.

**Anahtarlar pakette.** `anahtarlar.lkp` her zaman yönetim panelinin açık imza anahtarını içerir. **Kilit açma anahtarlarını pakete ekle** seçiliyse (varsayılan) tüm mobil ve USB anahtarlar da eklenir. Kurulum bunları yönetici yetkisiyle KilitX servisinin korumalı klasörüne aktarır (`kilitx-istemci anahtar-yukle`). Böylece bilgisayar yönetime hiç bağlanmadan da mobil kodla ya da USB anahtarla açılabilir. Bilgisayar yönetime ilk bağlandığında güncel anahtarlar panelden gelir ve paketten gelenlerin yerini alır. Dosya şifrelidir: bilgisayarda ya da tahtada açılınca içindeki anahtarlar okunmaz. Şifre programın içinde olduğundan bu, kaynak kodu inceleyen kararlı birine karşı tam koruma değildir; paketi yine de öğrencilerin erişemeyeceği yerde saklayın. Eski panellerin ürettiği düz `anahtarlar.json` dosyaları da kabul edilir.

> ⚠ Anahtarlar eklenmiş paket, tüm öğretmenlerin mobil anahtarlarını içerir. Paketi (USB bellek, paylaşım klasörü) öğrencilerin erişemeyeceği bir yerde saklayın.

Kilit açma anahtarı tanımlı olmayan bir bilgisayar açılışta kilitlenmez ve "Kilit anahtarı tanımlı değil" uyarısı gösterir. Anahtar geldiğinde (yönetime bağlanınca ya da paketten) kilit kendiliğinden devreye girer.

Aynı pencerede sessiz kurulum komutu hazır olarak gösterilir; paket oluşturulduysa komuta anahtar dosyası da eklenir (Windows `/ANAHTARLAR=<dosya>`, Linux `--anahtarlar <dosya>`). Yönetim bilgisayarının güvenlik duvarı kuralları da tek tıkla (yönetici onayıyla) eklenebilir.

### Otomatik giriş (öğrenci bilgisayarı şifre sormadan açılır)

Öğrenci kurulumunda işletim sistemi varsayılan olarak şifre sormadan oturum açacak şekilde ayarlanır; ekranı KilitX korur. KilitX kaldırılınca eski hâline döner.

- **Windows kurulum programı:** "Otomatik giriş" sayfasında bilgisayarın hangi kullanıcıyla açılacağı listeden seçilir ve hesabın şifresi yazılır (PIN değil). Şifre "İleri"ye basınca doğrulanır ve kayıt defterine düz metin yazılmaz, Windows'un korumalı LSA deposunda saklanır. Sessiz kurulum: `/OTOMATIKGIRIS=1 /OTOMATIKGIRISKULLANICI=ogrenci /OTOMATIKGIRISSIFRE=...` (ayarlamamak için `/OTOMATIKGIRIS=0`). Kullanıcı verilmezse ilk kurulumda ve paketteki `kur.bat` ile hesap ve şifresi bir pencerede sorulur. Panelden yapılan uzaktan güncellemeler bu ayara dokunmaz. Elle: `kilitx-servis.exe otomatik-giris-kur <kullanıcı>` (şifre `KILITX_OTOMATIK_GIRIS_SIFRE` ortam değişkeninden), `otomatik-giris-kaldir`.
- **Linux kurulum programı (.run):** LightDM, GDM ve SDDM desteklenir. Hesap kurulumda listeden seçilir. `--sessiz` kurulumda da (paketteki `kur.sh` dahil) sorulur: masaüstünde pencerede, SSH ya da konsolda yazıyla; kurulumu yapan hesap kendiliğinden seçilmez. Hiç soru sorulmasın istiyorsanız `--otomatik-giris <kullanıcı>` ya da `--otomatik-giris-yok` ekleyin. Kapatmak için `--otomatik-giris-kaldir`.

Soru sorulabilecek bir konsol yoksa (ör. terminalsiz uzaktan dağıtım) kurulum beklemez. Windows'ta otomatik giriş ayarlanmaz. Linux'ta önceki seçim korunur; seçim yoksa ve bilgisayarda tek kullanıcı hesabı varsa o kullanılır, birden çok hesap varsa ayarlanmaz.

**Sonradan değiştirmek (panel ve telefon):** Ana ekranda bilgisayarları seçip sağ tıklayın, **🔑 Otomatik Giriş…**. Pencerede bilgisayarların hesap listesi ve şimdiki ayar görünür; hesabı seçin (Windows'ta şifresini de yazın) ve **Otomatik girişi aç**ın ya da **kapat**ın. Ayar o bilgisayarın KilitX servisine şifreli ve panelce imzalı gider; şifre ağda açık dolaşmaz, öğrenci hesabındaki program göremez. Aynı pencere **Ayarlar → 🖥 Bilgisayarlar** sekmesinden de açılır. Telefonda yönetici anahtarıyla **⋯ → Otomatik giriş**. İstemci 1.29 ve çalışan KilitX servisi gerekir.

Bilgisayar açılınca seçilen hesapta KilitX hemen başlar ve ekranı kilitler. Bunun için panelde "açılışta kilitle" ayarının açık ve bir kilit açma anahtarının tanımlı olması gerekir. Windows'ta başka biri kendi hesabıyla oturum açsa da sonraki açılışta yine seçilen hesap kullanılır. Hesabın şifresi sonradan değişirse kurulumu yeniden çalıştırıp yeni şifreyi yazın.

### Linux kurulum programı (Debian / Ubuntu / Pardus, önerilen)

Her sürümde 64 bit için `KilitX-Setup-<sürüm>-amd64.run`, 32 bit için `KilitX-Setup-<sürüm>-i386.run` yayımlanır (bilgisayarın mimarisi `dpkg --print-architecture` ile öğrenilir; yanlış dosya çalıştırılırsa kurulum doğru dosyanın adını söyler). 32 bit paketler Debian 12 (bookworm) i386 üzerinde derlenir. **Pardus 23 (23.5) için** `KilitX-Setup-<sürüm>-pardus23-amd64.run` dosyasını kullanın (bkz. [Pardus 23 ve Debian 12 için ayrı sürüm](#pardus-23-235-ve-debian-12-için-ayrı-sürüm)). Bu tek dosya iki `.deb` paketini de içinde taşır.
Çalıştırıldığında bilgisayar türünü (öğrenci / öğretmen / tam), öğrenci kurulumunda yönetim bilgisayarının adresini ve grubu sorar.
`whiptail` varsa sorular pencereli gösterilir.

```bash
sudo sh KilitX-Setup-1.2.0-amd64.run                    # soru sorarak kurar
sudo sh KilitX-Setup-1.2.0-amd64.run --ogrenci --sunucu 192.168.1.10 --grup 10-A --sessiz
sudo sh KilitX-Setup-1.2.0-amd64.run --ogretmen --sessiz
sudo sh KilitX-Setup-1.2.0-amd64.run --kaldir
sudo sh KilitX-Setup-1.2.0-amd64.run --yardim
```

- Paketleri `apt` ile kurar, böylece eksik kütüphaneler otomatik yüklenir.
- Öğrenci ayarlarını `/etc/kilitx/kurulum.json` dosyasına yazar. Bu dosyaya yalnızca root yazabilir.
- `ufw` etkinse güvenlik duvarı kurallarını ekler. Kaldırma işlemi kuralları da siler.
- İstemci tüm kullanıcılar için oturum açılışında başlar (`/etc/xdg/autostart`). Yönetim paneli uygulama menüsüne eklenir.
- Yalnızca paketleri çıkarmak için: `sh KilitX-Setup-1.2.0-amd64.run --cikar klasor/`

#### Pardus 23 (23.5) ve Debian 12 için ayrı sürüm

Pardus 23.x, Debian 12 (bookworm) tabanlıdır ve glibc 2.36 kullanır. Genel `amd64` dosyaları Ubuntu 24.04 üzerinde derlenir ve glibc 2.39 ister, bu yüzden Pardus 23'e kurulamaz.
Pardus 23 için her sürümde Debian 12 üzerinde derlenmiş ayrı dosyalar yayımlanır:

| Dosya | İçerik |
|---|---|
| `KilitX-Setup-<sürüm>-pardus23-amd64.run` | Kurulum programı (önerilen) |
| `kilitx-istemci_<sürüm>-1pardus23_amd64.deb`, `kilitx-yonetim_<sürüm>-1pardus23_amd64.deb` | Debian paketleri |
| `lab-istemci_<sürüm>-1pardus23_amd64.deb` | Geçiş paketi: 1.24 ve öncesi istemciler uzaktan güncellemede bu adı arar (programın eski adı). Elle kurmayın |
| `kilitx-linux-pardus23-amd64.tar.gz` | Yalnızca çalıştırılabilir dosyalar |
| `LINUX-PARDUS23-SHA256SUMS.txt` | Sağlama toplamları |

```bash
sudo sh KilitX-Setup-1.4.1-pardus23-amd64.run                 # soru sorarak kurar
sudo sh KilitX-Setup-1.4.1-pardus23-amd64.run --ogrenci --sunucu 192.168.1.10 --grup 10-A --sessiz
```

Seçenekler genel kurulumla aynıdır. Genel `amd64` kurulumu Pardus 23'te çalıştırılırsa kurulum durur ve indirilmesi gereken Pardus dosyasının adını yazar.
Pardus 23 dosyaları Debian 12 ve türevlerinde de çalışır. Daha yeni sistemlerde (Debian 13, Ubuntu 24.04) de kurulabilir, ancak bu sistemlerde genel `amd64` dosyası önerilir.
Pardus 23 desteği süreklidir: her sürüm etiketinde bu dosyalar otomatik derlenir. Debian 12 ile Pardus 23 deposundan güncellenmiş bir sistemde sessiz kurma ve kaldırma testinden geçer. Her push'ta ve her hafta da CI'da Debian 12 üzerinde derlenip test edilir.

#### Öğrenci bilgisayarlarında X11 önerilir

Wayland, programların ekran görüntüsü almasına izin vermez ve tam ekran pencereleri sınırlar.
Bu yüzden **Wayland oturumunda uzak masaüstü çalışmaz** ve kilit ekranı daha kolay atlatılabilir.
Panelde bilgisayarın işletim sistemi bilgisinin yanında `(Wayland)` veya `(X11)` yazar.

Kurulum programı, öğrenci kurulumunda giriş yöneticisini algılar. Wayland varsayılansa **X11'e geçmeyi önerir**:
- **GDM** (GNOME; Debian, Ubuntu): `/etc/gdm3/daemon.conf` (Ubuntu'da `custom.conf`) dosyasına `WaylandEnable=false` yazılır.
- **SDDM** (KDE Plasma): giriş ekranı X11'e alınır ve varsayılan oturum "Plasma (X11)" olur. Gerekirse `kwin-x11` paketi kurulur.
- **LightDM** (Xfce, MATE, Cinnamon, Pardus): zaten X11 kullanır, değişiklik gerekmez.

Değiştirilen dosyaların yedeği `*.kilitx-yedek` olarak saklanır. Değişiklik yeniden başlatınca geçerli olur.
```bash
sudo sh KilitX-Setup-1.2.0-amd64.run --x11       # yalnızca X11'e geç (paket kurmadan)
sudo sh KilitX-Setup-1.2.0-amd64.run --wayland   # geri al
sudo sh KilitX-Setup-1.2.0-amd64.run --ogrenci --sessiz --x11   # sessiz kurulum + X11
```
GNOME 49 ve sonrası X11 oturumunu kaldırdı. Bu sürümlerde öğrenci bilgisayarlarına Xfce gibi X11 kullanan bir masaüstü kurmanız önerilir (`sudo apt install xfce4 lightdm`).

Paketleri elle kurmak isterseniz:
```bash
sudo apt install ./kilitx-istemci_*.deb   # öğrenci (eski lab-istemci paketinin yerine geçer)
sudo apt install ./kilitx-yonetim_*.deb   # öğretmen
```

### Elle kurulum

#### 1. Öğretmen bilgisayarı
1. `kilitx-yonetim.exe` dosyasını çalıştırın.
2. Güvenlik duvarında şu portlara izin verin (yönetici komut isteminde):
   ```bat
   netsh advfirewall firewall add rule name="KilitX TCP" dir=in action=allow protocol=TCP localport=7877,7878,7883
   netsh advfirewall firewall add rule name="KilitX UDP" dir=in action=allow protocol=UDP localport=7879
   ```
3. **Anahtarlar → Mobil Anahtar** bölümünden her öğretmen için bir mobil anahtar oluşturun ve öğretmenin telefonundaki uygulamaya girin (bkz. **KilitX Mobil** bölümü).

#### 2. Öğrenci bilgisayarları
1. `kilitx-istemci.exe` dosyasını örneğin `C:\Program Files\KilitX\` klasörüne kopyalayın.
2. Güvenlik duvarında TCP 7880 portuna izin verin:
   ```bat
   netsh advfirewall firewall add rule name="KilitX Dosya" dir=in action=allow protocol=TCP localport=7880
   ```
3. Oturum açılışında otomatik başlaması için yönetici komut isteminde `kilitx-istemci.exe kur` komutunu çalıştırın; tüm kullanıcılar için ayarlanır, yönetici değilseniz yalnızca kendi hesabınız için (kaldırmak için `kilitx-istemci.exe kaldir`).
4. İsteğe bağlı ayarlar (ilk çalıştırmada bir kez verilir, sonra kaydedilir):
   ```bat
   kilitx-istemci.exe --grup 10-A
   kilitx-istemci.exe --sunucu 192.168.1.10
   ```
   Sunucu ve istemciler farklı alt ağlardaysa istemci paneli diğer IP gruplarını tarayarak da bulur (192.168.0.0/16, 172.16.0.0/16, 10.0.0.0/16); daha hızlı bağlanması ya da panel bu aralıkların dışındaysa `--sunucu` verin.
5. **KilitX penceresi için kısayol (isteğe bağlı):** Hedefi `"C:\Program Files\KilitX\kilitx-istemci.exe" pencere` olan bir kısayol koyun. Pencerede **Kilitle** ve **Dosyalar** düğmeleri bulunur.

### Güncelleme (GitHub üzerinden)

Yönetim paneli açılışta GitHub'daki son sürümü denetler. Yeni sürüm varsa alttaki durum çubuğunda **🆕 Yeni sürüm: v…** bağlantısı görünür. Elle denetlemek için **❓ Hakkında → 🔄 Güncellemeleri denetle** kullanılır. **⬇ İndir ve Kur** düğmesi bu bilgisayara uygun dosyayı indirir, yayındaki SHA-256 listesiyle doğrular ve kurar:

| Panelin kurulu olduğu sistem | İndirilen dosya | Nasıl kurulur |
|---|---|---|
| Windows 64 / 32 bit | `KilitX-Setup-<sürüm>-x64.exe` / `-x86.exe` | Yönetici onayıyla sessiz kurulum. Önceki bileşen seçimi ve istemci ayarları korunur. Panel kapanır, kurulum bitince yeniden açılır. |
| Debian / Ubuntu (amd64, i386) | `kilitx-yonetim_<sürüm>-1_<mimari>.deb` | `apt-get install`, yönetici yetkisiyle (bkz. Yönetici yetkisi gereken işler). Panel yeniden açılır. |
| Pardus 23 / Debian 12 | `kilitx-yonetim_<sürüm>-1pardus23_amd64.deb` | Aynı şekilde. Pardus sürümü her zaman Pardus paketlerini indirir. |

- Panelin programı ve paketi 1.30'da `lab-yonetim` adından `kilitx-yonetim` adına geçti. 1.29 ve öncesi paneller güncellemeyi eski adla ister: her sürümde `lab-yonetim_…deb` adlı, içeriği aynı bir geçiş paketi yayımlanır; bir sonraki güncellemede paketin adı da değişir. Linux'ta `/usr/bin/lab-yonetim` yeni programa bağlantı olarak kalır, Windows'ta kurulum eski `lab-yonetim.exe` dosyasını ve kısayolları yeniler.
- Aynı bilgisayarda öğrenci istemcisi de kuruluysa (tam kurulum) o da birlikte güncellenir. Linux'ta çalışan istemci, oturum yeniden açılınca yeni sürüme geçer.
- Taşınabilir zip ile çalıştırılan panel kendini kurmaz; sürüm sayfasını açar.
- Açılıştaki denetim güncelleme penceresindeki kutuyla kapatılabilir.
- Öğrenci bilgisayarları panel güncellendikten sonra **⬆ Güncelle** penceresinden güncellenir (aşağıda).

### Öğrenci bilgisayarlarından uzaktan kaldırma
Ana ekranda bilgisayarları seçip **🗑 Programı Kaldır**'a basın ve onaylayın.
- Her bilgisayara, o bilgisayarın KilitX servisine ve o ana bağlı, panelin anahtarıyla imzalı bir komut gider. Servis yalnızca sabitlediği panelin imzasını kabul eder; komut 10 dakika sonra geçersizdir. Bu yüzden ağdaki sahte bir "yönetim" bilgisayarları kaldıramaz.
- Windows'ta kurulum programıyla kurulduysa onun kaldırıcısı çalışır (Programlar listesinden de silinir). Panelin kurulum paketiyle (`kur.bat`) kurulduysa `kaldir.bat` adımları uygulanır. Linux'ta paket (`apt-get purge kilitx-istemci`) ya da `kaldir.sh` adımları çalışır.
- Gerekenler: istemci 1.8.0 veya üstü, KilitX servisi çalışıyor ve bilgisayar çevrimiçi. Yönetim paneli de kurulu olan (öğretmen) bilgisayarlar uzaktan kaldırılmaz.

### Öğrenci bilgisayarlarından uygulama kaldırma
Bilgisayarları seçip sağ tıklayın, **🧹 Uygulamaları Kaldır…**. Pencerede seçilen bilgisayarlarda kurulu uygulamalar, kaç bilgisayarda olduklarıyla birlikte listelenir. Arayıp işaretleyin ve onaylayın; uygulamalar öğrenciye soru sorulmadan arka planda kaldırılır. Telefonda yönetici anahtarıyla **⋯ → Uygulamaları kaldır**.
- Listeyi ve kaldırmayı bilgisayardaki KilitX servisi yapar. Windows'ta kayıt defterindeki kaldırma kayıtları (Windows Installer, Inno Setup, NSIS ve sessiz kaldırma komutu olanlar) kullanılır; kaldırıcısı soru soran uygulamalar listede gri görünür. Linux'ta menüde görünen Debian paketleri ve Flatpak uygulamaları listelenir; `apt` başka paketleri de kaldıracaksa kaldırma yapılmaz.
- KilitX'in kendisi ve eklentileri listede yoktur. Komut her bilgisayarın servis kimliğine ve zamana bağlı, panelce imzalıdır (telefonda yönetici anahtarıyla şifreli). İstemci 1.29 gerekir.

### Uzak terminal (öğrenci ve kiosk bilgisayarları)
Bilgisayarları seçip sağ tıklayın, **⌨ Terminal…**. Her bilgisayar bir sekmede açılır; yazdığınız komut açık sekmede ya da **Tüm sekmelere gönder** ile hepsinde birden çalışır ve çıktısı canlı görünür. Koridor ve kantin ekranları gibi kiosk bilgisayarlar da KilitX istemcisi olduğundan aynı yolla yönetilir.
- Komutu bilgisayardaki KilitX servisi yönetici yetkisiyle çalıştırır: Windows'ta SYSTEM hesabında PowerShell, Linux'ta root olarak `sh`. `cd` ile değiştirilen klasör sonraki komutlarda korunur; yukarı / aşağı ok önceki komutları getirir.
- Komut girdi beklemez (etkileşimli programlar çalışmaz), en fazla 5 dakika sürer; **⏹ Durdur** komutu ve başlattığı programları sonlandırır. Çıktı 512 KB'ta kesilir.
- Her komut panel anahtarıyla, o bilgisayarın servis kimliğine ve zamana bağlı imzalanır ve yalnızca bir kez çalışır: öğrenci komut uyduramaz, yakaladığı bir komutu yeniden çalıştıramaz. Çalıştırılan komutlar panel günlüğüne yazılır. İstemci 1.29 gerekir.

### Bilgisayarları uzaktan açma (Wake on LAN / WLAN)
Kapalı bilgisayarları **⏰ Hepsini Uyandır** (araç çubuğu), **⏰ Uyandır** (seçili bilgisayarlar) ya da kartın sağ tık menüsündeki **Uyandır** ile açın. Konsolda: `uyandir hepsi` veya `uyandir PC-05`.
- **Panel açılınca kendiliğinden:** *Ayarlar > 🖥 Bilgisayarlar* sekmesinde **Otomatik uyandır** işaretli bilgisayarlar (varsayılan: kapalı), panel açıldıktan yaklaşık 20 saniye sonra hâlâ bağlı değilse uyandırılır. Bu süre açık bilgisayarların panele bağlanması içindir. Uyandırma panel her açıldığında bir kez yapılır ve olay günlüğüne yazılır.
- İstemci, fiziksel ağ kartlarının MAC adreslerini (kablolu ve Wi-Fi) panele bildirir. Panel bunları saklar, bilgisayar kapalıyken de kullanır. Kartın ipucunda MAC adresleri ve kartlarda uyandırmanın durumu görünür.
- Panel "sihirli paketi" genel yayına, bilgisayarların ağlarının yayın adreslerine ve son bilinen IP adreslerine (UDP 9 ve 7) gönderir. Panel başka bir ağdaysa yönlendiriciler yayını geçirmez. O zaman aynı ağdaki açık 1.9+ bilgisayarlardan en fazla ikisi paketi kendi ağına yayar.
- KilitX servisi açılışta ağ kartlarında "sihirli paketle uyandır" ayarını açar:
  - Windows: kartın güç yönetimi ve gelişmiş ayarları (`Wake on Magic Packet`, `Shutdown Wake-On-Lan` …), `powercfg /deviceenablewake`. Ayrıca **Hızlı başlatma** kapatılır; açıkken çoğu kart kapalı bilgisayarı uyandıramaz. Kart yeniden başlatılmaz, bağlantı kopmaz; bazı ayarlar ilk yeniden başlatmadan sonra etkinleşir.
  - Linux: kablolu kartta `ethtool -s <kart> wol g`, Wi-Fi'da `iw phy <phy> wowlan enable magic-packet`, NetworkManager varsa bağlantıya kalıcı olarak `wake-on-lan` / `wake-on-wlan magic`. Paket `ethtool` ve `iw`'yi önerir.
- **BIOS/UEFI'de de açık olmalıdır:** "Wake on LAN", "Power On by PCI-E/PCI", "Resume by LAN" gibi. "ErP / EuP / Deep Sleep" kapalı olmalıdır. Bu ayar yazılımla değiştirilemez.
- Bilgisayar en az bir kez 1.9+ istemciyle bağlanmalı ki MAC adresi bilinsin.
- **Wake on WLAN** çoğu bilgisayarda yalnızca **uyku** durumundan çalışır. Tamamen kapalı bilgisayar Wi-Fi üzerinden genellikle açılamaz; bunun için kablolu bağlantı gerekir.

### Bildirim alanı simgesi (Windows ve Linux)
Öğrenci bilgisayarında KilitX, görev çubuğunun sağ altındaki bildirim alanında simge olarak görünür. Üzerine gelince sürüm, yönetim bağlantısı ve grup görünür. Sağ tık menüsü:

- **Kilitle:** Bilgisayarı sormadan, hemen kilitler; kilidi öğretmen açar. Kilidi açacak bir yol yokken (panel bağlantısı, çevrimdışı mobil kod veya USB anahtar) seçilemez.
- **Dosyalar:** KilitX klasörünü (`~/KilitX`) açar. İçindeki `Gelen` klasöründe dosya transferiyle, `Drive` klasöründe Google Drive'dan ya da telefondan gelen dosyalar bulunur.
- **Süre Sayacı:** Geriye sayan sayacı açar (bkz. [Süre sayacı](#süre-sayacı)).
- **KilitX durumu:** Sürümü ve program hakkındaki bilgiyi gösterir.

Öğrencinin programı kapatabileceği bir "Çıkış" seçeneği yoktur. Windows simgeyi "gizli simgeler" (^) altına koyabilir; her zaman görünmesi için görev çubuğu ayarlarından açılabilir. Linux'ta simge Cinnamon (Pardus), KDE ve XFCE'de görünür; GNOME'da AppIndicator eklentisi gerekir.

### Süre sayacı
Sınav, etkinlik ya da sunum için geriye sayan sayaç. Kilit açıkken bildirim alanındaki simgenin sağ tık menüsünden açılır; kilit ekranında gösterilmez.

- Saat ve dakika seçilir (en fazla 23:59) ya da hazır sürelerden birine basılır. Kalan süre saat ve dakika olarak büyük, saniye küçük gösterilir; son dakikada turuncuya döner.
- Bilgisayar kilitlense de sayaç sürer; kilit açılınca simgenin menüsünden yeniden görülebilir. Sayaç penceresini kapatmak sayacı durdurmaz; **Sayacı durdur** durdurur.
- Süre dolunca ses çalar; kilit açıksa tam ekran "SÜRE DOLDU!" animasyonu çıkar. Tıklayınca ya da 15 saniye sonra kapanır.

### Aynı bilgisayarda birden çok kullanıcı
İstemci bilgisayardaki **tüm kullanıcı hesaplarında** başlar. "Kullanıcı değiştir" ile birden çok oturum açık kalırsa ekrandaki oturumun istemcisi çalışır, arka plandakiler bekler ve oturumları öne gelince devam eder. Kurulum sırasında arka planda açık duran Windows oturumlarında istemciyi KilitX servisi başlatır. Hangi hesap açık olursa olsun bilgisayar panelde **tek kayıt** olarak görünür; ad ve grup tüm hesaplarda ortaktır (kaydı KilitX servisi tutar). 1.24.0 ve öncesinde ayrı görünen hesapların kayıtları, o hesapla ilk girişte kendiliğinden birleşir.

### Öğrenci bilgisayarlarını uzaktan güncelleme

Araç çubuğundaki **⬆ Güncelle** penceresi, öğrenci bilgisayarlarını yönetim panelinin sürümüne getirir. Bilgisayarları önce panel güncellenir, sonra istemciler.

1. Pencerede her bilgisayarın sürümü, platformu (Windows 64/32 bit, Linux 64/32 bit, Pardus 23) ve KilitX servisinin durumu görünür. Güncellenebilenler seçili gelir.
2. **⬆ … bilgisayarı güncelle** düğmesine basınca panel, gereken dosyaları GitHub'dan **bir kez** indirir ve sürümün resmi imzasını doğrular.
3. Öğrenci bilgisayarları dosyaları panelden yerel ağ üzerinden çeker. Öğrenci bilgisayarlarının internete çıkması gerekmez.
4. Öğrenci bilgisayarındaki **KilitX servisi** imzayı ve SHA-256 özetini yeniden doğrular. Yalnızca daha yeni bir sürümse kurar.
   - Windows'ta kurulum programını sessiz çalıştırır. İstemci kısa süre kapanıp yeni sürümle açılır.
   - Linux'ta paketi `apt-get` ile kurar ve istemciyi yeniden başlatır.
   - Kilitli bilgisayar kilitli kalır.

Durum sütununda ilerleme ve hata iletileri görünür. Bilgisayar yeni sürümle bağlanınca **✔ Güncel** yazar.

> **1.6.0'dan eski öğrenci bilgisayarlarına** yeni sürümü bir kez elle kurun: kurulum programı, `.run` dosyası veya **📦 Kurulum** paketi. KilitX servisi 1.6.0 ile gelir ve sonraki güncellemeler uzaktan yapılır.

### KilitX servisi (öğrenci bilgisayarı)

1.6.0 ile istemciyle birlikte yönetici yetkili küçük bir servis kurulur:

- Windows: `kilitx-servis.exe`, "KilitX\Servis" zamanlanmış görevi olarak SYSTEM hesabıyla çalışır.
- Linux: `kilitx-servis.service` systemd birimi olarak root ile çalışır.

**Kapatmaya karşı koruma (Windows):**

- Öğrenci (standart kullanıcı) servisi durduramaz; görevini ve dosyalarını değiştiremez.
- İstemci ve kilit ekranı, standart kullanıcının Görev Yöneticisi'nden sonlandırmasına kapalıdır. Bir yolla kapatılırsa ya da çökerse servis birkaç saniye içinde yeniden başlatır.
- Servisin kendisi kapanırsa zamanlanmış görev onu en geç bir dakika içinde yeniden başlatır.
- Bilgisayarda **yönetici** olan biri korumayı aşabilir ve programı kaldırabilir: öğrenci hesapları standart kullanıcı olmalıdır.

Linux'ta servisi systemd yeniden başlatır; oturumdaki istemciyi yeniden başlatan bir bekçi yoktur.

Servis yalnızca `127.0.0.1:7882` üzerinden istemci ajanına hizmet verir ve iki iş yapar:

- **Uzaktan güncelleme.** Servis yalnızca GitHub Actions'ın gizli anahtarla imzaladığı resmi sürümleri (`*SHA256SUMS.txt.sig`) kurar. Bu yüzden ne öğrenci ne de ağdaki sahte bir "yönetim bilgisayarı" bu yolla başka bir program kurdurabilir. Eski bir sürüme geri dönülemez.
- **Çevrimdışı mobil kod.** Öğretmenlerin mobil kod anahtarları yönetimden şifreli gelir. Şifreleme, servisin panelde ilk görüşte sabitlenen kimliğine göre yapılır (X25519 + ChaCha20-Poly1305). Anahtarlar yalnızca servisin okuyabildiği klasörde saklanır:
  - Linux: `/var/lib/kilitx`, izin 700
  - Windows: `%ProgramData%\KilitX\servis`, yalnızca SYSTEM ve Yöneticiler

  Yönetim bilgisayarına ulaşılamazken girilen kodu servis doğrular. Aynı kod bir bilgisayarda bir kez geçer ve dakikada en fazla 5 hatalı deneme kabul edilir.

- **Panel imzası.** Yönetim panelinin de kalıcı bir imza anahtarı vardır (`panel.key`, panelin veri klasöründe). Panel her anahtar paketini imzalar. Servis panelin açık anahtarını sabitler: kurulum paketinden (`anahtarlar.lkp`), yoksa 1.6'dan yükseltilen bilgisayarlarda ilk imzalı paketten. Sonra yalnızca o panelin imzaladığı paketleri kabul eder; öğrenci servise kendi anahtarını yükleyemez, öğretmen anahtarlarını silemez. USB anahtar özetleri de bu imzalı paketle servise gider ve korumalı klasörde saklanır.

Yönetim paneli başka bir bilgisayara taşınırsa `panel.key` dosyasını da taşıyın. Taşınamadıysa öğrenci bilgisayarları yeni panelin paketlerini reddeder: yeni panelden kurulum paketi oluşturup kurun ya da öğrenci bilgisayarında yönetici olarak `kilitx-istemci panel-sifirla` (Windows: `"C:\Program Files\KilitX\kilitx-servis.exe" panel-sifirla`) çalıştırın.

Bir bilgisayar yeniden kurulursa servisin kimliği değişir. Panel bu durumda mobil anahtarları göndermez ve günlüğe uyarı yazar. Yönetici **🔑 Anahtarlar** penceresinin altından yeni kimliği onaylar.

Silinen bir mobil anahtar, çevrimdışı bilgisayarlardan ancak yönetime yeniden bağlandıklarında kalkar.

### Konsol modu (grafik arayüz olmadan)
```bash
kilitx-yonetim --konsol
> liste
> kilitle hepsi
> ac PC-05
> mesaj Lütfen tahtaya bakın
> dosya C:\odev\calisma.pdf
> mobil Ayşe Yılmaz
> uyandir hepsi
```

### Yönetim paneli şifresi
Panel ilk açılışta bir yönetici şifresi belirlemenizi ister (en az 6 karakter). Sonraki açılışlarda bu şifre sorulur; 5 hatalı denemeden sonra 30 saniye beklenir. Şifre Argon2id özeti olarak `yonetim.json` içinde saklanır.
- **Otomatik giriş:** şifre belirlerken ya da **Ayarlar → 🔐 Panel** sekmesinden "Bu bilgisayarda panel açılırken şifre sorma" seçilebilir. Bu durumda bilgisayarınızın oturumunu kilitli tutun.
- Aynı sekmeden şifre değiştirilir ve **🔒 Paneli şimdi kilitle** ile panel şifre ekranına döner.
- Şifre ekranı açıkken panel arka planda çalışmaya devam eder; öğrenci bilgisayarları zamanlamaya göre kilitlenir.
- Şifreyi unuttuysanız paneli kapatıp `kilitx-yonetim --sifre-sifirla` çalıştırın; panel bir sonraki açılışta yeni şifre belirlemenizi ister.
- Konsol modu (`--konsol`) şifre sormaz; yalnızca bilgisayarın yerel kullanıcısı tarafından başlatılabilir.

### Yönetici yetkisi gereken işler
Panelin kendi güncellemesi ve eklentiyi bu bilgisayara kurmak yönetici yetkisi ister. Panel yönetici yetkisiyle çalışmıyorsa KilitX bir pencerede yönetici hesabının adını ve şifresini sorar. Şifre doğrulanır ve bu bilgisayarda yalnızca sizin kullanıcı hesabınızın açabileceği biçimde şifrelenip saklanır (Windows: DPAPI; Linux: size özel, bilgisayara bağlı şifreli dosya). Sonraki işlemlerde sorulmaz; şifre değişirse yeniden sorulur. Güncelleme penceresindeki **Unut** kayıtlı şifreyi siler.
- Linux: komut `sudo` ile çalışır; panelin açık olduğu hesabın şifresi kullanılır ve hesap `sudo` grubunda olmalıdır. Pencere kapatılırsa sistemin kendi yetki penceresi (pkexec) açılır.
- Windows: hesabınız yöneticiyse yalnızca Windows'un Evet / Hayır onayı çıkar. Standart hesapta işlem kayıtlı yönetici hesabıyla başlatılır; Windows güvenlik gereği yine bir kez Evet / Hayır onayı ister, şifre sormaz.

## Eklentiler

İki tür eklenti vardır: panelden uzaktan kurulan imzalı eklentiler (aşağıda) ve istemcinin [eklenti klasöründeki](#eklenti-klasörü-istemci) uygulamalar.

Panelden kurulan eklentiler KilitX'e gömülü değildir; ayrı depolarda geliştirilen, isteğe bağlı programlardır. Panelin **🧩 Eklentiler** penceresi solda aranabilir eklenti listesini (her eklentinin son sürümü, kaç bilgisayarda kurulu olduğu ve güncelleme bekleyen bilgisayarlar), sağda seçilen eklentinin ayrıntısını gösterir; eklentilerin işleri birbirinden bağımsız yürür. Yeni bir eklenti kendi deposu ve imza anahtarıyla `common/src/eklenti.rs` kataloğuna eklenir. Eklentiler:

| Eklenti | Ne yapar |
| --- | --- |
| [KilitX Pano](https://github.com/volkansari/kilitx-pano) | Dijital tabela: koridor ve kantin ekranlarında, laboratuvar bilgisayarlarında resim, video ve HTML uygulamalarından oluşan yayın; anlık mesaj ve acil durum uyarısı. |

Panelde **🧩 Eklentiler**:

1. **💻 Bu bilgisayara sunucu olarak kur**: eklentinin yönetim tarafını bu bilgisayara kurar (yönetici onayı istenir) ve web panelini açar. Pano panelindeki kanal kodunu kopyalayın.
2. Kanal kodunu, grubu ve **📺 Tam ekran** seçeneğini girin.
3. Öğrenci bilgisayarlarını seçip **⬇ Kur / güncelle**. **⚙ Ayarları uygula** ayarları değiştirir, **🗑 Kaldır** eklentiyi kaldırır.

Güvenlik:

- Panel dosyaları eklentinin GitHub sürümünden bir kez indirir ve yerel ağdan dağıtır; öğrenci bilgisayarlarının internete çıkması gerekmez.
- Her eklenti sürümü eklentinin **kendi** Ed25519 anahtarıyla imzalanır. KilitX bu anahtarın açık yarısını yalnızca o eklenti için tanır; KilitX'in kendi imza anahtarı başka depoya verilmez. Panel ve öğrenci bilgisayarındaki servis imzayı ayrı ayrı doğrular.
- Kur / ayarla / kaldır komutları panel anahtarıyla, her bilgisayarın servis kimliğine ve zamana bağlı imzalanır (10 dakika geçerli); ağdaki başka biri eklenti kurduramaz.
- Uzaktan eklenti işlemi için öğrenci bilgisayarında bu özelliği bilen KilitX sürümü ve çalışan KilitX servisi gerekir.

### Uzaktan müzik (Öğretmen Takip)

Öğretmen Takip'in yöneticiye özel **Müzik** sekmesi, seçilen bilgisayardaki bir klasörün ve alt klasörlerinin müziklerini gösterir; bilgisayarın hoparlöründen çalar, duraklatır, durdurur ve sesini ayarlar. Yönetim panelinin açık olması gerekmez, bilgisayarın internete bağlı ve KilitX'in çalışıyor olması yeterlidir (istemci 1.41+).

- **Klasör:** uygulamadan seçilir ve bilgisayarda (o Windows / Linux hesabında) saklanır. Seçilmemişse hesabın **Müzik** klasörü kullanılır. Yalnızca bu klasörün içindeki ses dosyaları çalınabilir; en fazla 5000 dosya listelenir.
- Müzik bilgisayar kilitliyken de çalar ve pencere açmaz. Zil çalarken duraklar, zil bitince kaldığı yerden sürer.
- Eklentiler müziği zil gibi görür: AKAC eklentisi anfiyi müzikten önce açar, müzik bitince kapatır.
- Komut yalnızca yönetici anahtarıyla kabul edilir; dosya adları bulutta şifrelidir.
- ffmpeg gerekir (bkz. **ffmpeg** notu).

### Toplu öğrenci çağrısı (Öğretmen Takip)

Aynı sınıftan birden çok öğrenci birlikte çağrılınca sınıfın tahtasında tek tam ekran mesaj açılır: üstte sınıf, altında öğrencilerin adları alt alta, sola dayalı ve aynı büyüklükte, en altta gideceği yer (istemci 1.43+). 8 addan sonra ikinci, 20 addan sonra üçüncü sütun açılır. Sütuna sığmayan ad kısaltılır: "Ayşe Nur Işık" yerine "A. N. Işık". Daha eski istemci de adları alt alta, daha küçük yazıyla gösterir.

### Sesli anons (Öğretmen Takip)

Öğretmen Takip'ten öğrenci çağrılınca, yönetici açtıysa çağrı sınıfın tahtasından ve seçilen bilgisayardan (ör. anfiye bağlı olan) **Türkçe olarak okunur**: önce kısa bir dikkat sesi çalar, ardından metin iki kez okunur (istemci 1.42+). Kilitliyken de okunur; çalan müzik duraklar, AKAC eklentisi anfiyi açıp kapatır. İnternetten ses indirilmez, metin bilgisayarda seslendirilir. Komut yalnızca yönetici anahtarıyla kabul edilir.

- **Windows 10 / 11:** Türkçe Windows'ta ses hazırdır. Yoksa **Ayarlar → Zaman ve Dil → Konuşma → Ses ekle → Türkçe** ile kurulup bilgisayar yeniden başlatılır. Windows 7 / 8'de okunmaz.
- **Linux:** `espeak-ng` gerekir; istemci paketi önerilen paket olarak kurar.
- Türkçe ses yoksa yalnızca dikkat sesi çalar.

### Eklenti klasörü (istemci)

İstemci, program klasöründeki `eklentiler` klasörünü (`C:\Program Files\KilitX\eklentiler`; Linux: `/usr/lib/kilitx/eklentiler`) birkaç saniyede bir tarar ve içindeki uygulamaları eklenti olarak kendiliğinden yükler; silineni durdurur. İstemciyi yeniden başlatmak gerekmez.

- **Yükleme ve silme:** öğrenci bilgisayarında **KilitX** penceresi → **🧩 Eklentiler** → **➕ Eklenti yükle…** / **🗑 Sil**. Yönetici onayı istenir. Komutla (yönetici): `kilitx-istemci eklenti-kur <klasör ya da program>`, `eklenti-sil <kimlik>`, `eklenti-liste`. Klasöre elle kopyalamak da yeterlidir.
- **Panelden uzaktan kurma ve silme:** panelde **🧩 Eklentiler** penceresinin sol listesinde, eklenti klasörüne kurulan eklentiler de görünür. AKAC panelin Windows kurulumuyla gelir; başka bir eklenti **➕ Eklenti ekle…** ile (`eklenti.json` ya da tek program seçilerek) listeye alınır. Eklentiyi, ardından yalnızca istediğiniz bilgisayarları seçip **⬇ Kur / güncelle** ya da **🗑 Kaldır** deyin; yönetici onayı sorulmaz. Bilgisayar açık olmalı, KilitX servisi çalışmalıdır (panel ve istemci 1.41+).
- **Panelden açıp kapatma:** kurulu eklentiler panelde **Ayarlar → 🖥 Bilgisayarlar** sekmesinde, bilgisayar seçilince **🧩 Eklentiler** başlığı altında görünür. **Çalışmasın** seçilip kaydedilen eklenti o bilgisayarda yüklenmez ve zilde çalışmaz; yeni kurulan eklenti kapatılmadıkça çalışır. Panele bir kez eklentisini bildirmiş bilgisayar kapalıyken de ayarlanabilir; ayar, bilgisayar bağlanınca uygulanır ve panel kapalıyken de geçerlidir.
- **Tek program** (`.exe`): istemciyle birlikte başlar.
- **Alt klasör:** programı ve `eklenti.json` tanımını içerir:

```json
{
  "id": "akac",
  "ad": "AKAC anfi",
  "surum": "1.0.0",
  "aciklama": "…",
  "program": "akac.exe",
  "baslat": ["--arka-planda"],
  "olaylar": {
    "acilis": { "arg": ["kapat"] },
    "zil-once": { "arg": ["ac"], "bekle_ms": 500 },
    "zil-sonra": { "arg": ["kapat"] }
  }
}
```

`baslat` verilirse program istemciyle birlikte o argümanlarla başlar. `olaylar` programı olay anında çalıştırır: `acilis` (eklenti yüklendi), `zil-once` (zil, komutun bitmesini ve `bekle_ms` süresini bekler), `zil-sonra`. Komut 10 saniyede bitmezse durdurulur ve zil yine çalar. Zilin türü `KILITX_ZIL` ortam değişkenindedir: `ogrenci`, `ogretmen`, `bitis`, `el` (panel / telefon), `sayac`, `muzik` (uzaktan çalınan müzik), `anons` (sesli anons).

Güvenlik: klasöre yalnızca yönetici yazabilir. Uzaktan kurma ve silme komutunu panel, hedef bilgisayarın servis kimliğine ve zamana bağlı olarak imzalar; servis imzayı, dosya listesinin ve her dosyanın SHA-256 özetini doğrulamadan kurmaz. Eklentiler KilitX servisinin değil, oturumdaki kullanıcının yetkisiyle çalışır. Eklenti programının kendi yayıncı imzası denetlenmez; yalnızca güvendiğiniz programları kurun.

**AKAC eklentisi** (`eklentiler/akac`): USB'ye takılı AKAC "Amfi Kapama Açma Cihazı" (2268:07D2) ile anfiyi zilden önce açar, zil bitince kapatır. Cihaz komutu onayladıktan sonra anfinin ısınması için 2 saniye beklenir, bu yüzden zil yaklaşık 2 saniye geç başlar. Anfinin bağlı olduğu bilgisayara panelin **🧩 Eklentiler** penceresinden uzaktan, sürümdeki `kilitx-eklenti-akac-x64.zip` ile elle ya da kurulum programında **AKAC eklentisi** seçilerek kurulur. Yalnızca Windows'ta çalışır. Aynı cihazı kullanan başka bir zil programı (ör. Zilenyum) kapatılmalıdır.

### Android ekranlar (TV kutusu, akıllı TV, tablet)

Android uygulaması olan eklentilerde (KilitX Pano) pencerede **📱 Android ekranlar** bölümü vardır. Android'de KilitX
servisi çalışmadığı için uygulama iki yolla kurulur:

1. **📲 İndirme adresini aç**: panel APK'yı eklentinin GitHub sürümünden indirir, eklentinin imzasıyla doğrular ve
   yerel ağda `http://<panel-ip>:7883/` adresinden sunar. Pencerede adres ve QR kodu görünür; cihazın tarayıcısıyla
   ya da telefonla indirilip kurulur. Adres yalnızca pencere açıkken çalışır.
2. **Ağ üzerinden hata ayıklama (ADB)**: cihazda bir kez Geliştirici seçenekleri → "Ağ üzerinden hata ayıklama"
   açılır. Cihaz IP adresiyle listeye eklenir; ilk bağlantıda cihazın ekranındaki onay "bu bilgisayara her zaman izin
   ver" ile verilir. Sonra panel uygulamayı kurar / günceller / kaldırır, ana ekran (Home) uygulaması yapar (cihaz
   açılınca doğrudan pano gelir) ve yukarıdaki kanal kodu ve grupla eşleştirir. Cihazın modeli, Android sürümü ve
   kurulu sürüm listede görünür.

Panelin ADB anahtarı (2048 bit RSA) veri klasöründe `adbkey` dosyasında bir kez üretilir; öğrenci bilgisayarlarına
gitmez. ADB açık bir cihaza bu anahtara izin verilmiş her bilgisayar bağlanabilir: ADB'yi yalnızca okul ağındaki
ekranlarda açık tutun.

## KilitX Mobil (telefon uygulaması)

Öğretmenin telefonuna kurulan Flutter uygulamasıdır (`mobil/` klasörü). Android ve iPhone için derlenir.

1. Yönetim panelinde **Anahtarlar → 📱 Mobil Anahtar** bölümünde öğretmen adını yazıp **Mobil Anahtar Oluştur**'a basın. `ABCD-EFGH-JKLM-NPQR` biçiminde bir anahtar gösterilir.
2. Öğretmen telefondaki uygulamada **Anahtar ekle**'ye basar ve anahtarı bir kez ekler: panelde gösterilen QR kodu **QR kodu okut** ile kamerayla okutur, panelden indirilip kendisine gönderilen QR kod resmini **QR kod resmi yükle** ile galeriden seçer ya da anahtarı elle yazar.
3. Uygulama her **30 saniyede değişen 5 haneli kodu** gösterir. Öğrenci bilgisayarının kilit ekranına bu kod yazılınca kilit açılır.

**Çok sayıda öğretmen için:**

- **Anahtarlar → 📥 Toplu Ekle (Excel)** sekmesinde öğretmen listesini Excel (`.xlsx`), CSV ya da metin dosyasından okuyun veya listeyi yapıştırın. Ad sütunu başlıktan bulunur ("Adı Soyadı", "Öğretmen" ya da ayrı "Adı" ve "Soyadı" sütunları); başlık yoksa adların yazdığı sütun alınır. Eski `.xls` biçimi okunmaz, Excel'de `.xlsx` ya da CSV olarak kaydedin. Anahtarı zaten olan öğretmenler işaretlenir ve varsayılan olarak atlanır. Seçilen her öğretmen için öğretmen anahtarı oluşturulur.
- **📦 QR kodlarını ZIP indir:** Toplu eklemeden sonra ya da **Kayıtlı Anahtarlar** listesinden tüm mobil anahtarların QR kodları tek ZIP dosyası olarak indirilir. Her QR kod ayrı bir PNG resmidir ve altında öğretmenin adı yazar. Dosya adları öğretmen adlarıdır; aynı adlar numaralanır (`Ayşe Yılmaz.png`, `Ayşe Yılmaz (2).png`). Yönetici anahtarları istenirse eklenir. Tek bir QR kod da penceresinden **PNG olarak kaydet** ile kaydedilebilir.
- ⚠ QR kodlar anahtarların kendisidir. ZIP dosyasını yalnızca ilgili öğretmenlerle paylaşın, işiniz bitince silin.

- Kod üretmek için internet gerekmez; telefonun, yönetim bilgisayarının ve öğrenci bilgisayarlarının **saati doğru** olmalıdır (±30 saniye tolerans vardır). İnternet yalnızca aşağıdaki [mobil bulut](#internetten-sınıf-yönetimi-mobil-bulut) özellikleri için kullanılır.
- Yönetim bilgisayarına bağlı bir öğrenci bilgisayarında kodu yönetim bilgisayarı doğrular. Bağlantı yokken kodu öğrenci bilgisayarındaki KilitX servisi doğrular. Anahtarlar bu servise şifreli olarak gönderilir ve yalnızca servisin okuyabildiği bir klasörde saklanır. Öğrenci hesabı anahtarları okuyamadığı için öğrenciler kod üretemez (bkz. [KilitX servisi](#kilitx-servisi-öğrenci-bilgisayarı)).
- Anahtarı kaybolan bir telefon için **Kayıtlı Anahtarlar** listesinden o anahtarı silin. Kodları yönetim bilgisayarında ve bağlı öğrenci bilgisayarlarında hemen geçersiz olur. O sırada bağlı olmayan bir bilgisayar, silinen anahtarı yönetim bilgisayarına yeniden bağlandığında öğrenir.
- Kod algoritması: HMAC-SHA256, 30 saniyelik adım, 5 hane (`common/src/totp.rs` ve `mobil/lib/totp.dart`; iki tarafın test vektörleri aynıdır).

### İnternetten sınıf yönetimi (mobil bulut)

Panelde açılırsa telefon, öğrenci bilgisayarlarına internet üzerinden komut gönderir. **Yönetim panelinin açık olması gerekmez**: bilgisayarlar komutları kendileri alır, panel açıldığında yapılanları öğrenir.

1. Yönetim panelinde **⚙ Ayarlar → 📱 Mobil** bölümünde **Mobil bulut köprüsü açık** kutusunu işaretleyin. Panel okul kimliğini üretir ve bilgisayarlara bildirir (bilgisayarların bir kez panele bağlanması gerekir).
2. **🔑 Anahtarlar → 📱 Mobil Anahtar** bölümünde anahtar oluştururken **Öğretmen** ya da **Yönetici** seçin. Gösterilen QR kodu telefondaki uygulamaya okutun. Daha önce eklenmiş anahtarlar için **QR kodu göster** ile yeni QR kodu okutmak yeterlidir; anahtar okula bağlanır.
3. Anahtar kartında **Sınıflarım (kilitle / aç)** (öğretmen) ya da **Sınıflar ve yönetim** (yönetici) düğmesi çıkar.

| | Öğretmen anahtarı | Yönetici anahtarı |
|---|---|---|
| 5 haneli kilit açma kodu | ✔ | ✔ |
| Giriş yaptığı sınıfı kilitleme ve kilidini açma | ✔ | ✔ |
| Herhangi bir sınıfı / tüm okulu kilitleme ve kilidini açma | | ✔ |
| Mesaj, zil, kapat / yeniden başlat / oturumu kapat, kapalıları uyandırma | | ✔ |
| Duyuru, bildirim, kilit ekranı resim / videosu (gruba göre, en fazla 25 MB) | | ✔ |
| Okul bilgileri, ders saatleri, genel ayarlar, gruplar | | ✔ |
| Giriş yaptığı sınıfa dosya gönderme | ✔ | ✔ |
| Giriş yaptığı sınıfta müzik / video oynatma ve yönetme | ✔ | ✔ |
| Başka sınıflarda, tüm bilgisayarlarda ya da paneldeki listeden oynatma | | ✔ |
| Başka sınıflara ya da tüm sınıflara dosya gönderme | | ✔ |
| Öğretmen anahtarı ekleme / silme | | ✔ (panel açılınca etkinleşir) |
| Yönetici anahtarı ekleme / silme | | yalnızca yönetim panelinden |

**Öğretmen ekranı:** yalnızca öğretmenin o gün **giriş yaptığı** sınıflar listelenir. Giriş, sınıftaki bir tahtanın kilidini kendi 5 haneli koduyla açmak ya da tahtanın kilit ekranındaki QR kodu **Tahtayı okut** ile okutmaktır. Sınıf gün boyunca listede kalır (tahta sonradan kilitlense de); ertesi gün liste boşalır. Her kartta kaç bilgisayarın açık ve kilitli olduğu, bilgisayarların tek tek durumu (kapalı, kilitli, açık ve kimin açtığı) görünür. **Kilitle** / **Kilidi aç** düğmeleri o sınıfın açık bilgisayarlarına uygulanır, **Dosya gönder** dosyayı yalnızca o sınıfa gönderir. Sınıfın tamamı yerine bilgisayarlar tek tek işaretlenip yalnızca onlar yönetilebilir. Sınıfı (grubu) atanmamış tahtalar uzaktan kilitlenemez ve onlara dosya gönderilemez; yönetim panelinden sınıf atanmalıdır. Öğrenci bilgisayarları ve yönetim paneli de öğretmen anahtarından gelen "tüm bilgisayarlar" komutlarını ve birden çok sınıfa dosya gönderimini reddeder (1.13 ve sonrası).

**Yönetici ekranı** (telefondaki uygulamada **Sınıflar ve yönetim**), sekmeler:

- **Sınıflar:** öğretmen ekranındakiler. Ek olarak her sınıf ve tüm bilgisayarlar için **Diğer** menüsü: mesaj gönder, zil çal, kapalıları uyandır (Wake on LAN), kapat, yeniden başlat, oturumu kapat.
- **Seçim:** sınıfların ve bilgisayarların yanındaki kutularla istenen sınıflar ve tek tek bilgisayarlar birlikte seçilir; alttaki çubuktan kilitlenir, açılır, oynatılır ya da **Diğer** menüsündeki komutlar gönderilir. Duyuru, bildirim, medya ve dosya gönderirken de **Gruplar** ve **Bilgisayarlar** ayrı ayrı seçilir; duyuru, bildirim ve medyada hiçbiri seçilmezse tüm bilgisayarlara gider. Tek tek seçim için panelde ve bilgisayarlarda KilitX 1.23 gerekir; eski sürümler böyle bir komutu uygulamaz.
- **Oynat** (sınıf kartında): telefondan en fazla 25 MB müzik ya da video seçilir; yönetici paneldeki oynatma listesinden de seçebilir (panel açık olmalı). Sınıftaki bilgisayarlardan yalnızca bazıları seçilebilir; tam ekran, ses, tekrar ayarlanır, oynarken duraklatılır, sarılır ya da durdurulur.
- **Duyurular:** kilit ekranında gösterilen duyuruları listeleme, ekleme (başlık, kısa özet, ayrıntı, bitiş tarihi, hedef sınıflar ve bilgisayarlar) ve silme.
- **Bildirimler:** kilit açıkken öğrenci ekranında pencere olarak açılan bildirimleri listeleme, ekleme (başlık, metin, pencere boyutu, "Okudum" onayı istensin mi, bitiş tarihi, hedef sınıflar ve bilgisayarlar) ve silme.
- **Medya:** telefondaki resim ya da videoyu kilit ekranı gösterisine ekleme (en fazla 25 MB), silme; hedef sınıflar ve bilgisayarlar seçilir. Dosya parçalar hâlinde şifreli yüklenir, bilgisayarlar indirip özetini doğrular.
- **Ayarlar:** okul bilgileri, ders saatleri, genel ayarlar (kilit seçenekleri, üç ders zili ve melodileri, kilit ekranı mesajı, kullanılmayan kilitli bilgisayarın kapanma süresi, günlük kapanma saatleri, engellenen programlar) ve gruplar.
- **Anahtarlar:** kayıtlı anahtarları listeleme; yeni **öğretmen** anahtarı oluşturup QR kodunu gösterme ve öğretmen anahtarı silme. Yönetici anahtarları ve telefonun kendi anahtarı buradan silinemez.

Telefon okul ekranındayken anahtarın hâlâ geçerli olduğunu her işlemden önce ve 30 saniyede bir denetler. Telefondan yapılan değişiklikler bilgisayarlara hemen gider; panel henüz almadıysa ekranda "yönetim paneli açılınca onun listesine de eklenecek" notu görünür.

### Tahtayı okutma ve dosya gönderme

Mobil kodla açılabilen her öğrenci bilgisayarının ve akıllı tahtanın kilit ekranında, **Kilidi Aç** düğmesiyle açılan panelin sağında bir **tahta QR kodu** vardır (çok küçük ekranlarda gösterilmez). Telefondaki uygulamanın üst çubuğundaki **Tahtayı okut** (QR simgesi) düğmesiyle okutulur.

- QR kodunda tahtanın adı, sınıfı, IP ve MAC adresi bulunur. Telefon bunları ekranda göstermez; sınıfı dosya gönderirken seçili getirmek için kullanır.
- Telefondaki her anahtar için kilidi açacak **5 haneli kod** üretilir; kod tahtaya yazılır. Bunun için internet gerekmez.
- Anahtar okula bağlıysa (mobil bulut) **Dosya gönder** düğmesi çıkar. Dosya okutulan tahtanın sınıfına gider; öğretmen anahtarıyla başka sınıf seçilemez, ama sınıftaki bilgisayarlar tek tek seçilebilir. Okutulan tahtanın sınıfı o gün öğretmenin **Sınıflarım** ekranında da görünür. Yönetici anahtarı **Sınıflar** sekmesindeki **Diğer → Dosya gönder** ile tahta okutmadan bir sınıfa ya da **tüm sınıflara** gönderebilir. Her tür dosya, en fazla 25 MB.
- Dosya telefonda okulun ortak anahtarıyla şifrelenip parçalar hâlinde buluta yüklenir. Seçilen sınıflardaki açık bilgisayarlar birkaç saniyede indirir, özetini doğrular ve **`KilitX/Drive/<sınıf>`** klasörüne koyar (tüm sınıflara gidenler `Tüm Sınıflar` klasörüne); ekranda "Öğretmenden yeni dosya" bildirimi çıkar. O sırada kapalı olan bilgisayarlar açılınca alır (parçalar bulutta 7 gün kalır). **Yönetim panelinin açık olması gerekmez.**
- Yönetim paneli açılınca dosyayı sınıfın **Google Drive** klasörüne de koyar ([Google Drive paylaşımı](#google-drive-paylaşımı) kuruluysa; klasörde aynı adlı dosya varsa güncellenir). Böylece dosya Drive'da kalır, sonradan kurulan bilgisayarlara da gider. Yalnızca tek tek seçilen bilgisayarlara gönderilen dosya Drive'a konmaz. Drive eşitlemesi dosyayı bilgisayarda aynı yere yazar, iki kopya oluşmaz.
- QR kodu gizli bilgi içermez; kilidi açmak ve dosya göndermek için telefonda panelden alınmış geçerli bir anahtar gerekir. Panelde silinen anahtarla dosya gönderilemez.

- Komutlar açık ve internete bağlı bilgisayarlara birkaç saniyede ulaşır; 3 dakikadan eski komutlar uygulanmaz (kapalı bir bilgisayar sonradan açılınca eski "kilidi aç" komutunu uygulamaz).
- Kalıcı değişiklikler (duyuru, medya, ayarlar…) bilgisayarlara hemen uygulanır. Yönetim paneli açılınca bunları kendi verisine alır ve sonraki paketlerle tüm bilgisayarlara gönderir; değişiklikler 30 gün saklanır.
- Uzak masaüstü, dosya gönderme, Google Drive, güncelleme, uzaktan kaldırma gibi işlemler yalnızca yönetim panelinden yapılır.
- Telefondan eklenen ya da silinen öğretmen anahtarları yönetim paneli açılınca geçerli olur, çünkü anahtarları öğrenci bilgisayarlarındaki KilitX servisine panel dağıtır. Yönetici anahtarları telefondan eklenemez ve silinemez.
- **Panelde silinen anahtar hemen geçersiz olur:** telefon okula bağlanamaz (açık ekranı da en geç 30 saniyede kapanır) ve gönderdiği komutlar reddedilir. Panel, geçerli anahtarların listesini kendi imzasıyla buluta yazar; öğrenci bilgisayarları panele bağlı olmasalar da bu listeyi alır ve silinen anahtarın komutlarını ve 5 haneli kodlarını kabul etmez. Yöneticilikten çıkarılan anahtarın yönetici komutları da aynı şekilde reddedilir.
- Altyapı: Firebase Realtime Database (kurallar `bulut/` klasöründe). **Her okul kendi ücretsiz veritabanını kullanır**; KilitX'in ortak bir veritabanı yoktur. Bilgisayarlar ve telefonlar yalnızca okulun panelde yazılı adresine bağlanır. Ücretsiz planda aynı anda yaklaşık **100 bağlantı** sınırı vardır: her açık öğrenci bilgisayarı bir bağlantı kullanır.
- **Bulut ayarlarının tümü panelden yapılır** (**Ayarlar → 📱 Mobil**): veritabanını bağlama, köprüyü açma / kapama, saklama süreleri, buluttaki verileri silme, okul kimliğini yenileme ve web uygulamasını kendi adresinizde yayınlama.
- **Veritabanını bağlama** (bir kez, yaklaşık 5 dakika; adımlar panelde de yazar):
  1. [Firebase konsolunu](https://console.firebase.google.com/) açıp Google hesabıyla giriş yapın. Ayrı bir üyelik gerekmez; Google hesabınız yoksa giriş sayfasından ücretsiz açın.
  2. **Proje oluştur**'a basıp bir ad yazın. Google Analytics'i kapatabilirsiniz. Ücretsiz Spark planı yeterlidir.
  3. Sol menüde **Realtime Database**'i (Firestore değil) bulup **Veritabanı oluştur**'a basın; konum olarak Belçika'yı (`europe-west1`), sonra **Kilitli modda başlat**'ı seçin.
  4. Panelde **Güvenlik kurallarını kopyala**'ya basın. Konsoldaki **Kurallar** sekmesindeki metnin tamamını silip kopyaladığınızı yapıştırın ve **Yayınla**'ya basın.
  5. **Veri** sekmesindeki `https://` ile başlayan adresi panele yapıştırıp **Dene ve bağla**'ya basın; bir adım eksikse panel bağlamaz. Sonra köprüyü açın.
- **Telefonları bağlama:** Köprü açıkken panelde **Bağlantı QR kodunu göster**'e basın. Öğretmen, KilitX Mobil'de **⚙ Ayarlar → Bağlantı QR kodunu okut** ile kodu okutur ya da gönderdiğiniz resmi **QR kod resmi yükle** ile seçer. Veritabanı adresi ve okul kimliği telefona geçer, telefondaki anahtarlar okula kendiliğinden bağlanır. Herkes aynı kodu kullanır. Veritabanını değiştirince ya da okul kimliğini yenileyince yeni kodu bir kez okutmak yeterlidir (uygulama 1.22 ya da sonrası). Kod anahtar içermez, yine de öğrencilerle paylaşmayın: okul kimliğini bilen biri buluttaki kayıtları silebilir.
- **QR kod okutulamıyorsa (şifreli metin):** Öğretmen ya da yönetici anahtarının ve okul bağlantısının QR kodu altındaki **Şifreli metin oluştur** düğmesi, aynı bilgiyi şifreli bir metin ve ayrı bir parola olarak verir. Telefonda anahtar için **Anahtar ekle → Şifreli metinle ekle**, bağlantı için **⚙ Ayarlar → Şifreli metinle ekle** kullanılır. Metni ve parolayı ayrı yollardan gönderin. Parolayı panel rastgele üretir (60 bit); metin PBKDF2-HMAC-SHA256 ve ChaCha20-Poly1305 ile şifrelenir.
- **1.21 ve öncesinden geçiş:** Ortak veritabanını kullanan okullarda panel güncellenince telefondan internet üzerinden yönetim durur ve ortak veritabanındaki kayıtlar silinir. Yukarıdaki adımları tamamlayıp bağlantı QR kodunu telefonlara okutun. 5 haneli kodlar ve USB anahtarlar çalışmaya devam eder. Önce öğrenci bilgisayarlarını ve telefonlardaki uygulamayı 1.22 ya da sonrasına güncelleyin. 1.22 ve sonrası ortak veritabanına hiç bağlanmaz; telefondan yönetim, okulun kendi veritabanı bağlanınca yeniden çalışır.

**Güvenlik:** Firebase yalnızca bir posta kutusudur; her kayıt şifreli ve imzalıdır (ChaCha20-Poly1305).
- Komut ve değişiklikler, gönderen telefonun mobil anahtarından türetilen anahtarla şifrelenir. Öğrenci bilgisayarında bunları mobil anahtarları saklayan KilitX servisi doğrular; öğrenci veya okul dışından biri komut uyduramaz. Öğretmen anahtarının yönetici işlemleri reddedilir.
- Bilgisayar durumları ve medya dosyaları okulun ortak anahtarıyla şifrelenir; bu anahtar telefonlara kendi anahtarlarıyla şifreli verilir ve bir anahtar silinince ya da yöneticilikten çıkarılınca yenilenir. Medya dosyalarının özeti imzalı değişiklik kaydında taşındığı için dosya değiştirilemez.
- Ortak anahtar öğrenci bilgisayarının yapılandırma dosyasında da bulunur; bu dosyayı okuyabilen bir öğrenci bilgisayar durumlarını okuyabilir ya da sahte durum yazabilir, ancak komut gönderemez. Okul kimliğini bilen biri kayıtları silerek komutların ulaşmasını engelleyebilir.
- Köprü panelden kapatılınca telefonların anahtar kayıtları silinir ve ortak anahtarlar yenilenir.

**Kurulum dosyaları:** Her sürümde `KilitXMobil-<sürüm>.apk` (Android) ve `KilitXMobil-<sürüm>-unsigned.ipa` (iPhone) yayımlanır.
- **Android:** APK dosyasını telefona indirip açın ("bilinmeyen kaynaklardan yükleme" izni istenir). APK hata ayıklama anahtarıyla imzalıdır. Google Play'e yüklemek için kendi imza anahtarınız gerekir.
- **iPhone:** Apple, imzasız uygulamaların kurulmasına izin vermez. IPA'yı Sideloadly veya AltStore gibi bir araçla kendi Apple kimliğinizle imzalayarak kurabilirsiniz. App Store veya TestFlight dağıtımı için Apple Developer hesabı gerekir.

**Web sürümü (kurulum gerektirmez):** https://labkilit.web.app
- Telefonun tarayıcısında açın, **Anahtar ekle** ile QR kodu okutun, QR kod resmini yükleyin ya da anahtarı elle girin. (Tarayıcıda resimden okuma için QR okuyucu ilk kullanımda internetten yüklenir.) Anahtar telefonun tarayıcısında (localStorage) saklanır; sayfa her açılışta kodları oradan üretir.
- Anahtarlar hiçbir sunucuya gönderilmez; site yalnızca uygulama dosyalarını sunar. Kodlar telefonda üretilir. (Mobil bulut kullanılıyorsa Firebase'e yalnızca anahtarla şifrelenmiş komutlar yazılır, anahtarın kendisi gönderilmez.)
- Tarayıcı menüsünden **Ana ekrana ekle** ile uygulama gibi kullanılabilir. Sayfa bir kez açıldıktan sonra internetsiz de çalışır (QR okutma için kamera izni ve ilk açılışta internet gerekir).
- Tarayıcı verileri (site verileri/çerezler) silinirse anahtarlar da silinir; yeniden eklenmesi gerekir. iPhone'da Safari, ana ekrana eklenmemiş sitelerin verilerini uzun süre kullanılmazsa silebilir; bu yüzden ana ekrana ekleyin.
- Her sürümde `KilitXMobil-web-<sürüm>.zip` de yayımlanır; isterseniz kendi sunucunuzda yayınlayabilirsiniz (HTTPS gerekir, aksi hâlde kamera açılmaz).
- **Kendi adresinizde yayınlama (isteğe bağlı):** Firebase konsolunda Hosting'i açın. **Proje ayarları → Hizmet hesapları → Yeni özel anahtar oluştur** ile JSON dosyasını indirin, panelde **Ayarlar → 📱 Mobil**'e verin, siteyi seçip **Web uygulamasını yayınla**'ya basın. Panel kendi sürümünün web paketini GitHub'dan indirir, imzasını doğrular ve sitenize yükler; sitedeki eski içerik değişir. Programda gömülü anahtar yoktur: verdiğiniz anahtar yalnızca yönetim bilgisayarında (`firebase-hizmet-anahtari.json`) saklanır ve panelden silinebilir.
- Sürüm yayınında GitHub'daki `FIREBASE_SERVICE_ACCOUNT` gizli değeri tanımlıysa site kendiliğinden güncellenir (`mobil/firebase.json`, `mobil/.firebaserc`). Elle yükleme: `cd mobil && flutter build web --release --no-web-resources-cdn && firebase deploy --only hosting:labkilit`.

**Kendiniz derlemek için** ([Flutter](https://flutter.dev) kurulu olmalı; iPhone için macOS ve Xcode gerekir):
```bash
cd mobil
sh hazirla.sh            # android/, ios/ ve web/ dosyalarını üretir
flutter test
flutter build apk --release
flutter build ios --release
flutter build web --release --no-web-resources-cdn
```

## Kilit ekranında resim ve video

Öğrenci bilgisayarları kilitliyken kilit ekranı, okulun tanıtım videosu veya duyuru afişleri gibi içerikleri tam ekran ve sırayla gösterebilir.

1. Yönetim panelinde **🖼 Medya** düğmesine basın.
2. **➕ Resim / Video Ekle…** ile dosyaları seçin. İsterseniz önce sınıf seçin; seçmezseniz tüm sınıflarda gösterilir. Resimlerin ekranda kalma süresini (5 sn – 2 dk) seçin.
3. Dosyalar öğrenci bilgisayarlarına arka planda iner ve hazır olanlar hemen gösterilmeye başlar. Listedeki ▲ ▼ düğmeleriyle sıra değiştirilir. "Göster" kutusu bir öğeyi silmeden geçici olarak kapatır.

Gösteri sırasında üstte okul adı ve saat, altta **Kilidi Aç** düğmesi durur; kilit açma paneli gösteriyi durdurmadan üstte açılır. Gösterinin tamamı penceredeki "Kilit ekranında tam ekran resim / video göster" kutusuyla kapatılabilir.

- **Resimler:** PNG, JPG, hareketli GIF, BMP, WEBP. Ekrana oranı korunarak sığdırılır.
- **Videolar:** MP4, WEBM, MKV, AVI, MOV, WMV, MPG. Ses olmadan ve sonuna kadar oynatılır. Zayıf bilgisayarlarda akıcı kalması için en fazla 1280 piksel genişlikte, saniyede 25 karede çözülür.
- **ffmpeg:** Videolar için öğrenci bilgisayarında [ffmpeg](https://ffmpeg.org) gerekir.
  - 64 bit Windows kurulumu (`KilitX-Setup-…-x64.exe`) ve `kilitx-windows-x64.zip` ffmpeg'i (LGPL) içinde getirir. Paneldeki **📦 Kurulum** paketine de eklenir.
  - Debian, Ubuntu ve Pardus'ta `kilitx-istemci` paketi ffmpeg'i önerilen paket olarak kurar. İnternet yoksa sonradan `sudo apt install ffmpeg` ile kurulabilir.
  - 32 bit Windows için ffmpeg dağıtılmaz. Video gerekiyorsa `ffmpeg.exe` dosyasını `kilitx-istemci.exe` ile aynı klasöre koyun.
  - ffmpeg yoksa videolar atlanır, resimler yine gösterilir.
- Dosyalar yönetim bilgisayarında veri klasörünün `medya` alt klasöründe saklanır. Öğrenci bilgisayarlarında `medya-onbellek` klasörüne iner. Sunucuya ulaşılamasa da inmiş dosyalar gösterilmeye devam eder. Listeden silinen dosyalar öğrenci bilgisayarlarından da silinir.

### Kilit ekranı yayın döngüsü

Kilit ekranı medyayı ve duyuruları şu sırayla, sürekli döndürür:

```
Video 1 → Duyuru 1 → Duyuru 2 → Duyuru 3 → Resim 1 → Duyuru 1 → Duyuru 2 → Duyuru 3 → Video 2 → …
```

- Videolar sonuna kadar oynatılır; resimler kendi süresince, duyurular kendi gösterim süresince ekranda kalır.
- Ekrana sığmayan uzun duyuru önce 3 saniye bekler, sonra yavaşça kaydırılır; süre kaydırma bitene kadar uzar.
- Duyurular beyaz bir kartta, ekran çözünürlüğüne göre ölçeklenerek gösterilir. Biçimli içerik güvenlik için süzülür: betik (JavaScript), dış sayfa, form ve dış adresten resim yüklenmez; resimler duyurunun içine gömülüdür, bu yüzden internet olmadan da görünür.
- Yalnızca medya varsa medya, yalnızca duyuru varsa duyurular döner. Hiçbiri yoksa bilgi ekranı görünür.
- Açılamayan ya da bozuk bir dosya atlanır, döngü sürer. Panelde medya ya da duyuru değişince ekran titremeden güncellenir; o an gösterilen öğe silinmediyse yarıda kesilmez.
- Sıralama: medya **🖼 Medya** penceresinde ▲ ▼, duyurular **📰 Duyurular → Duyurular ve Sıra** sekmesinde ⬆ ⬇ ile değiştirilir.
- 1.12 öncesi istemciler biçimli duyurunun düz metnini gösterir; mobil uygulama da duyuruları düz metin olarak listeler.

## Google Drive paylaşımı

Öğretmenler Drive'daki bir klasöre dosya yükler. Dosyalar birkaç dakika içinde laboratuvardaki öğrenci bilgisayarlarına gelir.

**Nasıl çalışır**
- Google hesabına **yalnızca yönetim bilgisayarı** bağlanır. Yetki anahtarı öğrenci bilgisayarlarına gönderilmez, öğrenciler Drive hesabına erişemez.
- Yönetim, Drive klasörlerini düzenli aralıklarla (varsayılan 60 saniye) kontrol eder ve yeni ya da değişen dosyaları indirir. Sonra dosyaları yerel ağ üzerinden (TCP 7877, mevcut dosya portu) istemcilere dağıtır.
- Öğrenci bilgisayarında dosyalar `~/KilitX/Drive/<klasör>` (Windows: `C:\Users\<kullanıcı>\KilitX\Drive`) altında eşitlenir.
  - Drive'dan silinen dosyalar öğrenci bilgisayarından da silinir.
  - Değişen dosyaların yeni sürümü gelir.
  - Kapalı olan bilgisayarlar açıldığında eksikleri tamamlanır.
  - Yeni dosya gelince öğrenciye bildirim gösterilir.
- **Tüm Sınıflar** klasörü bütün bilgisayarlara, grup klasörleri (ör. `10-A`) yalnızca o gruptaki bilgisayarlara gider.
- Google Dokümanlar, E-Tablolar ve Slaytlar; `docx`, `xlsx` ve `pptx` olarak gönderilir. Alt klasörler eşitlenmez.
- Eşitleme tek yönlüdür (Drive → öğrenci). Öğrencinin yerel kopyada yaptığı değişiklik Drive'a gitmez ve bir sonraki eşitlemede yerine Drive'daki sürüm gelir.
- **İndirilince Drive'dan sil** (☁ Drive → Eşitleme, varsayılan kapalı):
  - Açıkken dosya yönetim bilgisayarına indirildiği anda Drive'da çöp kutusuna taşınır (30 gün içinde geri alınabilir). Dosya yükleyen öğretmene aitse çöpe atılamaz; sınıf klasöründen çıkarılır.
  - Sunucudaki kopya öğrencilere gitmeye devam eder ve panelde **yalnızca sunucuda** olarak listelenir. **🗑 Kaldır** ile sunucudan ve öğrenci bilgisayarlarından silinir.
  - Aynı adla yeni bir dosya yüklenirse sunucudaki eski kopyanın yerini alır.

**Kurulum (yönetim panelinde ☁ Drive)**
1. Bir Google Cloud projesi hazırlayın (bir kez yapılır):
   - Drive API'yi etkinleştirin.
   - "OAuth izin ekranı"nı yapılandırın.
   - "Masaüstü uygulaması" türünde bir OAuth istemci kimliği oluşturun.
   - Harici izin ekranında yayın durumunu **Üretimde** yapın. "Test" durumunda Google bağlantıyı 7 günde bir düşürür.
2. İstemci kimliğini, gizli anahtarı ve okulun Google hesabının e-postasını girip **Google ile bağlan**'a basın. Tarayıcıda bu hesapla giriş yapıp izin verin. Google, uygulamanın doğrulanmadığına dair bir uyarı gösterebilir; kendi projeniz olduğu için devam edebilirsiniz.
3. Bağlanınca Drive'da otomatik olarak şu klasörler oluşturulur: `KilitX Paylaşım`, altında `Tüm Sınıflar` ve her grup için bir klasör. Yeni grup eklediğinizde **Klasörleri oluştur / güncelle**'ye basın. Var olan bir Drive klasörünü bağlantısıyla da ekleyebilirsiniz.
4. **Öğretmenler** bölümünden öğretmenlerin Google e-postalarını ekleyin. Öğretmenlere klasörde düzenleyici yetkisi verilir ve Google bilgilendirme e-postası gönderir.

Bağlantıyı kestiğinizde veya eşitlemeyi kapattığınızda öğrenci bilgisayarlarındaki Drive dosyaları kaldırılır.

**Sınıf hesabıyla doğrudan eşitleme (sunucusuz, isteğe bağlı)**
- ☁ Drive → **5. Sınıf hesapları** bölümünde bir gruba (ör. `10-A`) ayrı bir Google hesabı ve o hesaptaki bir klasör bağlanır. Hesaba yalnızca **okuma** izni verilir.
- O gruptaki bilgisayarların KilitX servisi yetkiyi panelden şifreli ve panel imzalı alır. Yetki yalnızca servisin okuyabildiği klasörde saklanır; öğrenci hesabı okuyamaz.
- Servis klasörü Drive'dan kendisi indirir: yönetim bilgisayarı kapalıyken ya da başka bir ağdayken de çalışır. Dosyalar öğrencinin `KilitX/Drive/<klasör>` klasörüne kopyalanır.
- Yönetim üzerinden gelen klasörler de gelmeye devam eder. Aynı klasör iki yoldan da geliyorsa dosya bir kez kopyalanır. Farklı klasörlerin adı aynıysa sınıf hesabınınki "(sınıf hesabı)" ekiyle ayrılır.
- Hesabı **✖ Kaldır** ile kaldırdığınızda bilgisayarlar bir sonraki bağlantıda hesabı ve bu klasörün dosyalarını siler.
- Servisin indirdiği dosyalar herkesin okuyabildiği, yalnızca servisin yazabildiği bir klasörde durur (Windows: `%ProgramData%\KilitX\servis\drive`, Linux: `/var/lib/kilitx-drive`).
- "İndirilince Drive'dan sil" seçeneği sınıf hesaplarına uygulanmaz (salt okuma).

## Diller (çok dilli arayüz)

Arayüz çok dillidir. Kaynak dil Türkçedir; çeviriler `locales/<dil>.json` (masaüstü) ve
`mobil/assets/locales/<dil>.json` (mobil) dosyalarındadır. Dil, panelde **Ayarlar → Genel → Dil**
bölümünden seçilir. Seçim öğrenci bilgisayarlarına da uygulanır.

Yeni bir dil eklemek ve çevirmek için `araclar/ceviri.py` kullanılır. Araç yapay zekâ çevirisini
(Claude), makine çevirisi servisleri ve çevirmenler için CSV dışa/içe aktarmayı ve CI denetimini
destekler:

```sh
python araclar/ceviri.py yeni-dil de Deutsch
python araclar/ceviri.py cevir --dil de          # ANTHROPIC_API_KEY gerekir
python araclar/ceviri.py denetle
```

Ayrıntılar: [locales/README.md](locales/README.md).

## Ağ mimarisi

```
           UDP 7879 (keşif)
 ┌──────────────┐ <──────────────────── ┌──────────────┐
 │kilitx-yonetim│  TCP 7878 (komutlar)   │ kilitx-istemci  │──┐ kilit ekranı (ayrı süreç,
 │ (öğretmen)   │ <────────────────────> │  (öğrenci)   │  │ kapatılırsa yeniden açılır)
 │  TCP 7877 ◄──┼── Drive, medya çekme   │  TCP 7880 ◄──┼──┘ dosya alma
 └──────────────┘    güncelleme          └──────────────┘
```

- Mesajlar uzunluk önekli JSON çerçeveleridir (`common/src/protocol.rs`).
- Dosya transferleri, sunucunun istemcilere dağıttığı rastgele **laboratuvar anahtarı** ile yetkilendirilir. Anahtarı bilmeyen bir bilgisayar dosya gönderemez. Dosya adları temizlenir (dizin geçişi engellenir), aynı adlı dosyanın üzerine yazılmaz.
- Mobil anahtarlar düz metin olarak yalnızca yönetim bilgisayarında saklanır. Öğrenci bilgisayarındaki KilitX servisine yalnızca o servisin açabileceği şekilde şifreli gönderilir. Bağlıyken kodu yönetim bilgisayarı, bağlı değilken servis doğrular; aynı kod bir bilgisayarda yalnızca bir kez kullanılabilir.
- Uzak masaüstü 1.6+ istemcilerde JPEG akışıdır. Kart önizlemeleri 3 saniyede bir 400 piksel genişliğindedir, açık uzak masaüstü penceresi ise seçilen FPS'te 1920 piksele kadardır.
- Uzaktan güncelleme dosyaları istemcilere panelin dosya portundan (TCP 7877) verilir. Servis yalnızca `127.0.0.1:7882` adresini dinler.
- Mobil bulut açıksa öğrenci bilgisayarları ve panel ayrıca Firebase Realtime Database'e HTTPS (443) ile bağlanır; telefon komutları canlı akışla (SSE) gelir (bkz. [mobil bulut](#internetten-sınıf-yönetimi-mobil-bulut), `common/src/bulut.rs`).

## Proje yapısı

```
common/    paylaşılan kod: modeller, protokol, çerçeveleme, Argon2/SHA-256,
           dosya transferi, sunucu keşfi, Türkçe tarih ve ders saati yardımcıları,
           kurulum.rs kurulum ayarları ve dağıtım betikleri, totp.rs mobil kod,
           bulut.rs mobil bulut (şifreli kayıtlar, Firebase Realtime Database)
yonetim/   yönetim paneli (egui): app.rs ana ekran, win_*.rs pencereler,
           net.rs ağ sunucusu, state.rs kalıcı veri, console.rs konsol modu
eklentiler/ istemcinin eklenti klasörüne kurulan eklentiler (akac: USB anfi açma kapama cihazı)
installer/ Inno Setup betiği (KilitX-Setup.exe)
packaging/ Linux .desktop dosyaları (deb paketleri için)
mobil/     KilitX Mobil: 5 haneli kod, internetten sınıf kilidi ve yönetim (Flutter: Android, iOS, web)
bulut/     mobil bulutun Firebase güvenlik kuralları (firebase deploy --only database)
assets/ikon/ uygulama simgesi (KilitX logosu); kaynak kilitx-kaynak.png, tüm boyutlar şununla üretilir:
           python assets/ikon/olustur.py   (pip install pillow)
istemci/   agent.rs arka plan ajanı, lock_ui.rs kilit ekranı, lesson_timer.rs ders sayacı, popup.rs bildirim,
           geri_sayim.rs süre sayacı, oturum.rs çoklu kullanıcı oturumu,
           eklentiler.rs eklenti klasörü, guc.rs uyku ve ekran koruyucu,
           pencere.rs KilitX penceresi, tray/ bildirim alanı, platform.rs Windows/Linux işlemleri
```

Veriler: yönetim `%APPDATA%\kilitx\yonetim.json`, istemci `%APPDATA%\kilitx\istemci.json`.
Bu konum `KILITX_DATA` ortam değişkeniyle değiştirilebilir.

## Güvenlik notları (önemli)

Bu yazılım kullanıcı oturumunda çalışan bir **sınıf yönetim aracıdır**; bir güvenlik ürünü değildir.
- Öğrenci hesapları **standart kullanıcı** olmalıdır. Yönetici yetkisi olan bir öğrenci ajanı kapatabilir.
- Ctrl+Alt+Del hiçbir uygulama tarafından engellenemez. Bu yüzden kilitliyken Görev Yöneticisi kapatılır ve kilit ekranı kapatılırsa ajan onu hemen yeniden açar.
- İstemci yapılandırma dosyası öğrencinin yazabildiği bir yerdeyse değiştirilebilir. Okul ortamında `KILITX_DATA` değişkenini, yalnızca yöneticinin yazabildiği bir klasöre (ör. `C:\ProgramData\KilitX`) yönlendirin.
- Ağ trafiği şifrelenmez (yerel okul ağı için tasarlanmıştır). Şifreler ağda dolaşmaz, ancak laboratuvar anahtarı açık gönderilir.
- Sunucu kapalıyken kilit USB anahtarla ya da mobil kodla açılabilir. Bunun için KilitX servisinin anahtarları yönetimden ya da kurulum paketinden almış olması gerekir.
- İstemci ajanı yönetim panelinin kimliğini doğrulamaz: aynı ağda sahte bir "yönetim" çalıştıran biri bilgisayarlara kilit/aç komutu gönderebilir. Anahtar paketleri ve uzaktan güncelleme imzalı olduğu için bu yolla anahtar yüklenemez ve program kurdurulamaz.
- Uzak masaüstü kontrolü, öğrenci oturumunda çalışan ajan üzerinden yapılır. Yönetici yetkisi isteyen pencereler (UAC onayı) ve Ctrl+Alt+Del uzaktan kontrol edilemez.
- Laboratuvar protokolü kimlik doğrulaması yapmaz; yerel ağa güvenilir. Uzaktan güncellemenin imzalı olması bu yüzden zorunludur. İmza anahtarı GitHub deposunda `KILITX_SIGNING_KEY` (ya da eski adıyla `LABKILIT_SIGNING_KEY`) gizli değeridir; kaybedilirse yeni anahtar ve yeni açık anahtarlı bir sürümün elle kurulması gerekir.
- Yoklama modülü bu sürümde yoktur.

## Test durumu

Linux'ta (Xvfb sanal ekran) uçtan uca test edilenler:
- Ağda otomatik sunucu keşfi
- Kilitleme, şifreyle kilit açma, yanlış şifre uyarısı (v1.1.0; v1.2.0 itibarıyla şifreyle açma kaldırıldı, mobil kodla açma gerçek cihazda henüz denenmedi)
- Kilit ekranı kapatılınca yeniden açılması
- Kilitliyken ve açıkken mesaj
- Onaylı bildirim ve onayın panele ulaşması
- Öğretmen → öğrenci ve öğrenci → öğretmen dosya transferi (bayt bayt doğrulandı)
- Engellenen programın kapatılması
- Panelden seçip kilit açma

`cargo test` birim testleri: HMAC-SHA256 (RFC 4231) ve 5 haneli kod üretimi, şifre özetleri, dosya transferi ve yetkilendirme, dosya adı temizleme, ders saati hesapları.

Windows'a özgü kod (klavye kancası, Görev Yöneticisi, `shutdown`, kayıt defteri) tip denetiminden geçti, ancak gerçek bir Windows makinesinde çalıştırılmadı. Okulda yaygınlaştırmadan önce bir bilgisayarda deneyin.
