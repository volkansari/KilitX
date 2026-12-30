//! Yöneticinin uzaktan çaldığı müzik (bkz. [`kilitx_common::muzik`]).
//!
//! Müzik bilgisayar kilitliyken de çalar ve pencere açmaz: her parça `kilitx-istemci oynatici` sürecinde, penceresiz
//! çalınır. Çalmaya başlarken ve bitince eklentilere bildirilir (AKAC anfiyi açıp kapatır). Zil çalarken müzik
//! duraklar, zil bitince kaldığı yerden sürer.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread;

use kilitx_common::muzik::{self as ortak, MuzikDurumu, MuzikHali, MuzikIslemi, MuzikYaniti};
use kilitx_common::oynat::{OynaticiKomutu, OynatmaAyari, OynatmaDurumu, OynatmaHali};
use kilitx_common::totp::unix_now;
use kilitx_common::tr;
use kilitx_common::util::{data_dir, load_json, save_json};
use serde::{Deserialize, Serialize};

use crate::oynatici::{self, Acilis};

/// Hesaplanan konumdan bu kadar sapınca (saniye) durum yeniden yazılır.
const SAPMA: i64 = 3;

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Ayar {
    /// Boş: kullanıcının Müzik klasörü
    klasor: PathBuf,
    ses: u8,
}

impl Default for Ayar {
    fn default() -> Self {
        Ayar { klasor: PathBuf::new(), ses: 70 }
    }
}

fn ayar_yolu() -> PathBuf {
    data_dir().join("muzik.json")
}

#[derive(Default)]
struct Calar {
    ayar: Option<Ayar>,
    /// Çalınanın klasörü: çalarken başka klasör seçilse de sıra bozulmaz
    kok: PathBuf,
    sira: Vec<String>,
    no: usize,
    sirayla: bool,
    durum: MuzikDurumu,
    surec: Option<(Child, ChildStdin)>,
    /// Her parçada artar; eski sürecin sonucu yeniyle karışmasın
    gen: u64,
    /// Zil çaldığı için duraklatıldı
    zil: bool,
}

static CALAR: Mutex<Option<Calar>> = Mutex::new(None);
static DEGISTI: AtomicBool = AtomicBool::new(false);

struct Kilit(MutexGuard<'static, Option<Calar>>);

impl std::ops::Deref for Kilit {
    type Target = Calar;
    fn deref(&self) -> &Calar {
        self.0.as_ref().expect("kilit() doldurur")
    }
}

impl std::ops::DerefMut for Kilit {
    fn deref_mut(&mut self) -> &mut Calar {
        self.0.as_mut().expect("kilit() doldurur")
    }
}

fn kilit() -> Kilit {
    let mut k = CALAR.lock().unwrap_or_else(|e| e.into_inner());
    k.get_or_insert_with(Calar::default);
    Kilit(k)
}

impl Calar {
    fn ayar(&mut self) -> &mut Ayar {
        self.ayar.get_or_insert_with(|| load_json(&ayar_yolu()).unwrap_or_default())
    }

    fn ayar_kaydet(&mut self) {
        if let Err(e) = save_json(&ayar_yolu(), self.ayar()) {
            eprintln!("[kilitx-istemci] Müzik ayarı kaydedilemedi: {e}");
        }
    }

    fn klasor(&mut self) -> Result<PathBuf, String> {
        let k = self.ayar().klasor.clone();
        if k.as_os_str().is_empty() {
            return ortak::varsayilan_klasor().ok_or_else(|| tr!("Müzik klasörü seçilmemiş").into());
        }
        if !k.is_dir() {
            return Err(tr!("Klasör bulunamadı: {klasor}", klasor = k.display()));
        }
        Ok(k)
    }

    fn gonder(&mut self, k: &OynaticiKomutu) {
        if let Some((_, stdin)) = &mut self.surec {
            let _ = writeln!(stdin, "{}", serde_json::to_string(k).unwrap_or_default()).and_then(|_| stdin.flush());
        }
    }

    fn sureci_kapat(&mut self) {
        self.gen += 1;
        if let Some((mut c, stdin)) = self.surec.take() {
            drop(stdin);
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    /// Şimdiki parça. `Err`: başlatılamadı.
    fn baslat(&mut self) -> Result<(), String> {
        let ad = self.sira.get(self.no).cloned().unwrap_or_default();
        let yol = ortak::dosya_yolu(&self.kok, &ad)?;
        self.sureci_kapat();
        let ses = self.ayar().ses;
        let ayar = OynatmaAyari { tam_ekran: false, ses, ..Default::default() };
        let (c, stdin, stdout) = oynatici::baslat(&Acilis { yol, ad: ad.clone(), ayar, penceresiz: true }).map_err(|e| e.to_string())?;
        self.surec = Some((c, stdin));
        self.durum = MuzikDurumu { hal: MuzikHali::Caliyor, dosya: ad, an: unix_now(), ses, ..Default::default() };
        if self.zil {
            self.gonder(&OynaticiKomutu::Duraklat);
        }
        DEGISTI.store(true, Ordering::SeqCst);
        let gen = self.gen;
        thread::spawn(move || izle(gen, stdout));
        Ok(())
    }

    /// Kuyrukta `yon` kadar ilerler; çalınamayan dosyaları atlar. `false`: o yönde çalınacak müzik kalmadı.
    fn ilerle(&mut self, yon: isize) -> bool {
        let bas = self.no;
        while let Some(n) = self.no.checked_add_signed(yon).filter(|n| *n < self.sira.len()) {
            self.no = n;
            match self.baslat() {
                Ok(()) => return true,
                Err(e) => self.durum.hata = e,
            }
        }
        self.no = bas;
        false
    }

    fn bitir(&mut self, hata: String) {
        self.sureci_kapat();
        self.sira.clear();
        self.durum = MuzikDurumu { hata, ..Default::default() };
        DEGISTI.store(true, Ordering::SeqCst);
    }

    fn caliyor(&self) -> bool {
        self.durum.hal != MuzikHali::Durdu
    }

    /// Oynatıcının bildirdiği konum. Beklenen konumdaysa durum değişmiş sayılmaz (buluta yazılmasın).
    fn konum_yaz(&mut self, d: &OynatmaDurumu) {
        // Çalarken gelen uyarı (ör. ses aygıtı açılamadı) uygulamada da görünsün.
        if self.durum.hata != d.mesaj {
            self.durum.hata = d.mesaj.clone();
            DEGISTI.store(true, Ordering::SeqCst);
        }
        // Zil için duraklatma kullanıcıya duraklatılmış gibi görünmez.
        if self.zil || self.durum.hal != MuzikHali::Caliyor {
            return;
        }
        let simdi = unix_now();
        let beklenen = i64::from(self.durum.konum) + simdi - self.durum.an;
        if self.durum.sure != d.sure || (beklenen - i64::from(d.konum)).abs() > SAPMA {
            (self.durum.konum, self.durum.sure, self.durum.an) = (d.konum, d.sure, simdi);
            DEGISTI.store(true, Ordering::SeqCst);
        }
    }

    fn simdiki_konum(&self) -> u32 {
        let k = i64::from(self.durum.konum) + (unix_now() - self.durum.an).max(0);
        let k = if self.durum.sure > 0 { k.min(self.durum.sure.into()) } else { k };
        k as u32
    }

    fn duraklat(&mut self) {
        if self.durum.hal == MuzikHali::Caliyor {
            (self.durum.konum, self.durum.an) = (self.simdiki_konum(), unix_now());
            self.durum.hal = MuzikHali::Duraklatildi;
            self.gonder(&OynaticiKomutu::Duraklat);
        }
    }

    fn surdur(&mut self) {
        if self.durum.hal == MuzikHali::Duraklatildi {
            self.durum.hal = MuzikHali::Caliyor;
            self.durum.an = unix_now();
            // Zil çalıyorsa bitince sürer.
            if !self.zil {
                self.gonder(&OynaticiKomutu::Surdur);
            }
        }
    }
}

/// Oynatıcı sürecini izler; parça bitince sıradakine geçer.
fn izle(gen: u64, stdout: ChildStdout) {
    let mut hata = String::new();
    let mut bitti = false;
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        let Ok(d) = serde_json::from_str::<OynatmaDurumu>(&line) else { continue };
        let mut c = kilit();
        if c.gen != gen {
            return;
        }
        if d.hal == OynatmaHali::Hata {
            hata = d.mesaj;
            break;
        }
        if d.hal.over() {
            bitti = true;
            break;
        }
        c.konum_yaz(&d);
    }
    if !bitti && hata.is_empty() {
        hata = tr!("Oynatıcı beklenmedik biçimde kapandı").into();
    }
    // Bu sırada gelen "çal" komutunun açtığı anfi kapatılmasın.
    let _sira = islem_kilidi();
    let mut c = kilit();
    if c.gen != gen {
        return;
    }
    if !(c.sirayla && c.ilerle(1)) {
        c.bitir(hata);
        drop(c);
        anfi(false);
    }
}

/// Eklentilere müziğin başladığını / bittiğini bildirir (anfi). Dönene kadar beklenir; `ISLEM` kilidiyle çağrılır.
fn anfi(acik: bool) {
    crate::eklentiler::ses_olayi("muzik", acik);
}

/// Zil başlarken (`true`) ve bitince çağrılır: müzik zile yer verir.
pub fn zil(basliyor: bool) {
    let mut c = kilit();
    c.zil = basliyor;
    if c.durum.hal == MuzikHali::Caliyor {
        if basliyor {
            c.durum.konum = c.simdiki_konum();
            c.durum.an = unix_now();
            c.gonder(&OynaticiKomutu::Duraklat);
        } else {
            c.durum.an = unix_now();
            c.gonder(&OynaticiKomutu::Surdur);
            DEGISTI.store(true, Ordering::SeqCst);
        }
    }
}

/// Buluttaki bilgisayar durumuna yazılan özet.
pub fn durum() -> MuzikDurumu {
    let mut c = kilit();
    let ses = c.ayar().ses;
    MuzikDurumu { ses, ..c.durum.clone() }
}

/// Son sorudan beri durum değişti mi (buluta hemen yazılsın)?
pub fn degisti() -> bool {
    DEGISTI.swap(false, Ordering::SeqCst)
}

/// İstemci kapanırken müzik arkada kalmasın.
pub fn birak() {
    let caliyordu = {
        let mut c = kilit();
        let onceki = c.caliyor();
        c.bitir(String::new());
        onceki
    };
    if caliyordu {
        anfi(false);
    }
}

fn cal(dosya: String, sirayla: bool) -> Result<(), String> {
    if !crate::media_player::ffmpeg_available() {
        return Err(tr!("ffmpeg bulunamadı").into());
    }
    let caliyordu = {
        let mut c = kilit();
        let kok = c.klasor()?;
        ortak::dosya_yolu(&kok, &dosya)?;
        c.caliyor()
    };
    // İlk notalar kaçmasın: anfi müzikten önce açılır.
    if !caliyordu {
        anfi(true);
    }
    let mut c = kilit();
    let sonuc = c.klasor().and_then(|kok| {
        (c.sira, c.no) = ortak::sira(&kok, &dosya);
        (c.kok, c.sirayla) = (kok, sirayla);
        c.baslat()
    });
    if let Err(e) = &sonuc {
        c.bitir(e.clone());
        drop(c);
        anfi(false);
    }
    sonuc
}

fn uygula(islem: MuzikIslemi, y: &mut MuzikYaniti) -> Result<(), String> {
    match islem {
        MuzikIslemi::Liste => {
            let klasor = kilit().klasor()?;
            y.liste = Some(ortak::listele(&klasor));
        }
        MuzikIslemi::Klasorler { yol } => y.klasorler = Some(ortak::klasorler(&yol)?),
        MuzikIslemi::KlasorSec { yol } => {
            let klasor = ortak::klasor_denetle(&yol)?;
            {
                let mut c = kilit();
                c.ayar().klasor = klasor.clone();
                c.ayar_kaydet();
            }
            y.liste = Some(ortak::listele(&klasor));
        }
        MuzikIslemi::Cal { dosya, sirayla } => cal(dosya, sirayla)?,
        MuzikIslemi::Duraklat => kilit().duraklat(),
        MuzikIslemi::Surdur => kilit().surdur(),
        MuzikIslemi::Durdur => {
            let caliyordu = kilit().caliyor();
            kilit().bitir(String::new());
            if caliyordu {
                anfi(false);
            }
        }
        MuzikIslemi::Onceki | MuzikIslemi::Sonraki => {
            let yon = if islem == MuzikIslemi::Sonraki { 1 } else { -1 };
            let mut c = kilit();
            if c.caliyor() && !c.ilerle(yon) {
                // Oynatıcı hiç başlatılamadıysa çalan müzik de kapanmıştır.
                if c.surec.is_none() {
                    let hata = c.durum.hata.clone();
                    c.bitir(hata);
                    drop(c);
                    anfi(false);
                }
                return Err(tr!("Klasörde başka müzik yok").into());
            }
        }
        MuzikIslemi::Ses { duzey } => {
            let mut c = kilit();
            let duzey = duzey.min(100);
            c.ayar().ses = duzey;
            c.ayar_kaydet();
            c.gonder(&OynaticiKomutu::Ses { duzey });
        }
    }
    DEGISTI.store(true, Ordering::SeqCst);
    Ok(())
}

/// Aynı anda tek işlem: art arda gelen komutlar ve biten parçalar sırasıyla işlenir.
static ISLEM: Mutex<()> = Mutex::new(());

fn islem_kilidi() -> MutexGuard<'static, ()> {
    ISLEM.lock().unwrap_or_else(|e| e.into_inner())
}

/// Yöneticinin işlemini uygular ve yanıtını hazırlar.
pub fn calistir(islem: MuzikIslemi) -> MuzikYaniti {
    let _sira = islem_kilidi();
    let mut y = MuzikYaniti::default();
    if let Err(e) = uygula(islem, &mut y) {
        y.hata = e;
    }
    y.durum = durum();
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_and_bell() {
        let mut c = Calar::default();
        let simdi = unix_now();
        c.durum = MuzikDurumu { hal: MuzikHali::Caliyor, dosya: "a.mp3".into(), konum: 10, sure: 60, an: simdi - 5, ses: 70, hata: String::new() };
        assert!((15..=16).contains(&c.simdiki_konum()));
        // Beklenen konum yeniden yazılmaz, sapan yazılır.
        c.konum_yaz(&OynatmaDurumu { konum: 15, sure: 60, ..Default::default() });
        assert_eq!(c.durum.konum, 10);
        c.konum_yaz(&OynatmaDurumu { konum: 40, sure: 60, ..Default::default() });
        assert_eq!(c.durum.konum, 40);
        c.duraklat();
        assert_eq!(c.durum.hal, MuzikHali::Duraklatildi);
        c.durum.an = simdi - 100;
        c.konum_yaz(&OynatmaDurumu { konum: 1, sure: 60, ..Default::default() });
        assert!((40..=41).contains(&c.durum.konum));
        c.surdur();
        assert_eq!(c.durum.hal, MuzikHali::Caliyor);
        c.bitir("hata".into());
        assert!(!c.caliyor() && c.durum.hata == "hata" && c.durum.dosya.is_empty());
    }

    #[test]
    fn queue_ends_and_skips_missing() {
        let mut c = Calar { sira: vec!["a.mp3".into(), "yok.mp3".into()], kok: std::env::temp_dir(), ..Default::default() };
        // Dosyası olmayanlar atlanır, sıra biter.
        assert!(!c.ilerle(1));
        assert_eq!(c.no, 0);
        assert!(!c.durum.hata.is_empty());
        assert!(!c.ilerle(-1));
    }
}
