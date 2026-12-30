//! Eklentiler penceresi: isteğe bağlı eklentileri (bkz. `kilitx_common::eklenti`) bu bilgisayara ve
//! öğrenci bilgisayarlarına kurar, günceller, ayarlar ve kaldırır.
//!
//! Eklentiler KilitX'e gömülü değildir; kullanmayan okulun bilgisayarlarına hiçbir şey kurulmaz. Panel
//! eklentinin dosyalarını kendi GitHub deposundan indirir ve eklentinin anahtarıyla doğrular; öğrenci
//! bilgisayarlarındaki KilitX servisi dosyayı panelden çeker, imzayı yeniden doğrular ve kurar. Kur /
//! ayarla / kaldır komutları panel anahtarıyla, her bilgisayarın servis kimliğine bağlı imzalanır.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText};
use kilitx_common::eklenti::{katalog, Eklenti, Eslestirme, Islem, Kurulu};
use kilitx_common::release::{is_newer, platform_label};
use kilitx_common::{i18n, tr, tr_noop};

use crate::eklenti::Surum;
use crate::state::{lock, SharedRef, UpdateState};
use crate::widgets::{dialog, section};

#[derive(Clone, Default)]
enum Is {
    #[default]
    Bos,
    Suruyor(String),
    Bitti(bool, String),
}

/// Arka planda öğrenilen bilgiler.
#[derive(Default)]
struct Bilgi {
    /// GitHub'daki son sürüm (eklenti kimliği → sonuç)
    son: BTreeMap<String, Result<Surum, String>>,
    /// Bu bilgisayarda kurulu sürüm (eklenti kimliği → sürüm; kurulu değilse `None`)
    yerel: BTreeMap<String, Option<String>>,
    /// Eklenti kimliği -> süren / biten iş (her eklentinin işi ayrı yürür)
    is: BTreeMap<String, Is>,
}

#[derive(Default)]
pub struct EklentiWin {
    pub open: bool,
    /// Seçili eklentinin katalogdaki sırası
    secili: usize,
    selected: BTreeSet<String>,
    ayar: Eslestirme,
    bilgi: Arc<Mutex<Bilgi>>,
    kaldir_onay: bool,
    /// Bu (yönetim) bilgisayardan kaldırma onayı bekleniyor
    yerel_kaldir_onay: bool,
    /// Eklenti listesindeki arama
    ara: String,
    android: AndroidUi,
    /// Eklenti klasörüne kurulan eklentiler (ör. AKAC anfi)
    yerel: crate::win_yerel_eklenti::YerelUi,
}

/// Android ekranlar bölümü (bkz. [`crate::android`]).
#[derive(Default)]
struct AndroidUi {
    /// Yerel ağda APK'yı sunan sunucu (pencere kapanınca durur)
    sunucu: Arc<Mutex<Option<crate::android::ApkSunucu>>>,
    /// İndirme adresinin QR kodu
    qr: Option<(String, egui::TextureHandle)>,
    yeni_adres: String,
    yeni_ad: String,
    /// Seçili cihazlar (adres)
    secili: BTreeSet<String>,
    /// Kurulumda ana ekran (Home) uygulaması yapılmasın
    ana_ekran_degil: bool,
    kaldir_onay: bool,
    /// Adres → durum ve iş
    satirlar: Arc<Mutex<BTreeMap<String, AndroidSatir>>>,
}

#[derive(Clone, Default)]
struct AndroidSatir {
    durum: Option<Result<crate::android::AndroidDurum, String>>,
    is: Is,
}

/// Sağ tık menüsünden seçilen işlem.
enum Eylem {
    /// Seçilen bilgisayarlara son sürümü kur / güncelle
    Kur(BTreeSet<String>),
    /// Seçilen bilgisayarlardan kaldır (önce onay sorulur)
    Kaldir(BTreeSet<String>),
}

struct Row {
    id: String,
    hostname: String,
    online: bool,
    platform: String,
    /// KilitX eklenti destekli (1.27+ servisli) mi
    destek: bool,
    kurulu: Option<Kurulu>,
    durum: Option<UpdateState>,
}

impl Row {
    /// Uzaktan işlem yapılamıyorsa nedeni (çevrilmemiş kaynak metin).
    fn engel(&self, e: &Eklenti) -> Option<&'static str> {
        if !self.online {
            Some(tr_noop!("Çevrimdışı"))
        } else if !self.destek {
            Some(tr_noop!("KilitX eski sürüm ya da servis çalışmıyor; önce güncelleyin"))
        } else if e.dosya(&self.platform).is_none() {
            Some(tr_noop!("Bu platform için yok"))
        } else {
            None
        }
    }
}

fn lock_bilgi(b: &Arc<Mutex<Bilgi>>) -> std::sync::MutexGuard<'_, Bilgi> {
    b.lock().unwrap_or_else(|e| e.into_inner())
}

impl EklentiWin {
    pub fn open_win(&mut self, sh: &SharedRef) {
        self.open = true;
        self.kaldir_onay = false;
        self.yerel_kaldir_onay = false;
        self.secili = self.secili.min(katalog().len().saturating_sub(1));
        self.yerel.yenile();
        self.ayar_yukle(sh);
        self.denetle(None);
    }

    fn eklenti(&self) -> &'static Eklenti {
        &katalog()[self.secili]
    }

    fn ayar_yukle(&mut self, sh: &SharedRef) {
        let e = self.eklenti();
        self.ayar = lock(sh).data.eklenti_ayarlari.get(e.id).cloned().unwrap_or_else(|| Eslestirme { tam_ekran: true, ..Default::default() });
        self.selected.clear();
    }

    fn ayar_kaydet(&self, sh: &SharedRef) {
        let mut s = lock(sh);
        s.data.eklenti_ayarlari.insert(self.eklenti().id.to_string(), self.ayar.clone());
        s.save();
    }

    /// Son sürümü ve bu bilgisayardaki sürümü arka planda öğrenir.
    fn denetle(&self, ctx: Option<&egui::Context>) {
        let bilgi = self.bilgi.clone();
        let ctx = ctx.cloned();
        std::thread::spawn(move || {
            for e in katalog() {
                let yerel = crate::eklenti::yerel_surum(e);
                lock_bilgi(&bilgi).yerel.insert(e.id.into(), yerel);
                let son = crate::eklenti::son_surum(e);
                lock_bilgi(&bilgi).son.insert(e.id.into(), son);
                if let Some(c) = &ctx {
                    c.request_repaint();
                }
            }
        });
    }

    fn rows(sh: &SharedRef, e: &Eklenti) -> Vec<Row> {
        let s = lock(sh);
        let mut v: Vec<Row> = s
            .clients
            .values()
            .map(|c| Row {
                id: c.id.clone(),
                hostname: c.hostname.clone(),
                online: c.online,
                platform: c.ext.info.platform.clone(),
                destek: c.ext.info.eklentiler.is_some() && c.ext.info.service_pub.len() == 32,
                kurulu: c.ext.info.eklentiler.as_ref().and_then(|v| v.iter().find(|k| k.id == e.id).cloned()),
                durum: c.ext.eklenti.get(e.id).cloned(),
            })
            .collect();
        v.sort_by_key(|r| (!r.online, r.hostname.to_lowercase()));
        v
    }

    /// Bir bilgisayara verilecek ayarlar: ekran adı bilgisayarın adı; grup boşsa KilitX grubu.
    fn eslestirme(ayar: &Eslestirme, c: &crate::state::ClientConn) -> Eslestirme {
        Eslestirme {
            kod: ayar.kod.trim().to_string(),
            ad: c.hostname.clone(),
            grup: if ayar.grup.trim().is_empty() { c.group.clone() } else { ayar.grup.trim().to_string() },
            tam_ekran: ayar.tam_ekran,
        }
    }

    /// Herhangi bir eklentide iş sürüyor mu?
    fn calisiyor(&self) -> bool {
        lock_bilgi(&self.bilgi).is.values().any(|i| matches!(i, Is::Suruyor(_)))
    }

    /// Seçili eklentide iş başlatır.
    fn baslat(&self, ctx: &egui::Context, f: impl FnOnce(&dyn Fn(String)) -> Result<String, String> + Send + 'static) {
        let bilgi = self.bilgi.clone();
        let ctx = ctx.clone();
        let id = self.eklenti().id.to_string();
        lock_bilgi(&bilgi).is.insert(id.clone(), Is::Suruyor(tr!("Hazırlanıyor…").into()));
        std::thread::spawn(move || {
            let ilerleme = |m: String| {
                lock_bilgi(&bilgi).is.insert(id.clone(), Is::Suruyor(m));
                ctx.request_repaint();
            };
            let sonuc = f(&ilerleme);
            lock_bilgi(&bilgi).is.insert(
                id.clone(),
                match sonuc {
                    Ok(m) => Is::Bitti(true, m),
                    Err(m) => Is::Bitti(false, m),
                },
            );
            ctx.request_repaint();
        });
    }

    /// Gönderim sonucunun metni.
    fn sonuc_metni(n: usize, atlanan: Vec<String>) -> Result<String, String> {
        let mut m = tr!("Komut {n} bilgisayara gönderildi; ilerleme listede görünür.", n = n).to_string();
        if !atlanan.is_empty() {
            m.push_str(&format!("\n{}: {}", tr!("Gönderilemeyenler"), atlanan.join(", ")));
        }
        if n == 0 {
            Err(m)
        } else {
            Ok(m)
        }
    }

    /// Eklentinin eski sürümü kurulu olan (ve işlem yapılabilen) bilgisayarlar.
    fn eskiler(rows: &[Row], e: &Eklenti, son: Option<&str>) -> BTreeSet<String> {
        let Some(son) = son else { return BTreeSet::new() };
        rows.iter().filter(|r| r.engel(e).is_none() && r.kurulu.as_ref().is_some_and(|k| is_newer(son, &k.surum))).map(|r| r.id.clone()).collect()
    }

    /// Sağ tık menüsünden seçilen işlemi seçili eklentiye uygular.
    fn eylem_uygula(&mut self, ctx: &egui::Context, sh: &SharedRef, ey: Eylem, rows: &[Row], son: Option<String>) {
        match ey {
            Eylem::Kur(ids) => {
                let Some(surum) = son else { return };
                if ids.is_empty() {
                    return;
                }
                self.selected = ids;
                self.kur(ctx, sh, surum, rows);
            }
            Eylem::Kaldir(ids) => {
                if ids.is_empty() {
                    return;
                }
                self.selected = ids;
                self.kaldir_onay = true;
            }
        }
    }

    /// Seçilen bilgisayarlara kurar ya da günceller.
    fn kur(&self, ctx: &egui::Context, sh: &SharedRef, surum: String, rows: &[Row]) {
        let e = self.eklenti();
        let ids: Vec<String> = self.selected.iter().cloned().collect();
        let mut platformlar: Vec<String> = rows.iter().filter(|r| self.selected.contains(&r.id)).map(|r| r.platform.clone()).collect();
        platformlar.sort();
        platformlar.dedup();
        let ayar = self.ayar.clone();
        let sh = sh.clone();
        self.ayar_kaydet(&sh);
        self.baslat(ctx, move |ilerleme| {
            crate::eklenti::hazirla(e, &surum, &platformlar, ilerleme)?;
            let eslestir = e.eslestirme && !ayar.kod.trim().is_empty();
            let (n, atlanan) = lock(&sh).eklenti_komutu(&ids, e.id, |c| Islem::Kur {
                surum: surum.clone(),
                eslestirme: eslestir.then(|| Self::eslestirme(&ayar, c)),
            });
            lock(&sh).log(tr!("🧩 {n} bilgisayara {eklenti} v{surum} kurulumu gönderildi", n = n, eklenti = e.ad, surum = surum));
            Self::sonuc_metni(n, atlanan)
        });
    }

    fn gonder(&self, ctx: &egui::Context, sh: &SharedRef, kaldir: bool) {
        let e = self.eklenti();
        let ids: Vec<String> = self.selected.iter().cloned().collect();
        let ayar = self.ayar.clone();
        let sh = sh.clone();
        if !kaldir {
            self.ayar_kaydet(&sh);
        }
        self.baslat(ctx, move |_| {
            let (n, atlanan) = lock(&sh).eklenti_komutu(&ids, e.id, |c| if kaldir { Islem::Kaldir } else { Islem::Ayarla(Self::eslestirme(&ayar, c)) });
            let ne = if kaldir { tr!("kaldırma") } else { tr!("ayar") };
            lock(&sh).log(tr!("🧩 {n} bilgisayara {eklenti} {islem} komutu gönderildi", n = n, eklenti = e.ad, islem = ne));
            Self::sonuc_metni(n, atlanan)
        });
    }

    pub fn show(&mut self, ctx: &egui::Context, sh: &SharedRef) {
        if !self.open {
            return;
        }
        let mut open = self.open;
        // Küçük ekranlarda (ör. 1366x768) ekranı kaplamasın: ekranın en çok %70'i / %75'i; elle büyütülebilir.
        let ekran = ctx.screen_rect().size();
        let boyut = [(ekran.x * 0.7).clamp(640.0, 860.0), (ekran.y * 0.75).clamp(420.0, 580.0)];
        dialog(ctx, tr!("Eklentiler"), &mut open, boyut).show(ctx, |ui| {
            ui.weak(tr!(
                "Eklentiler KilitX'e isteğe bağlı eklenen ayrı programlardır. Kullanmadığınız eklenti hiçbir bilgisayara kurulmaz. \
                 Dosyalar eklentinin GitHub sayfasından bir kez indirilir, eklentinin imzasıyla doğrulanır ve yerel ağdan dağıtılır."
            ));
            ui.add_space(4.0);
            egui::SidePanel::left("eklenti-liste").resizable(true).default_width(230.0).width_range(190.0..=380.0).show_inside(ui, |ui| {
                self.liste(ui, sh);
            });
            egui::CentralPanel::default().show_inside(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("eklenti-detay").auto_shrink([false, false]).show(ui, |ui| {
                    self.detay(ui, ctx, sh);
                });
            });
        });
        self.open = open && self.open;
        if !self.open {
            // APK indirme adresi yalnızca pencere açıkken sunulur.
            *self.android.sunucu.lock().unwrap_or_else(|e| e.into_inner()) = None;
            self.android.qr = None;
        }
        if self.calisiyor() || self.android.satirlar.lock().unwrap_or_else(|e| e.into_inner()).values().any(|s| matches!(s.is, Is::Suruyor(_))) {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    /// Sol taraftaki eklenti listesi: arama, her eklentinin özeti (kaç bilgisayarda kurulu, güncelleme var mı).
    fn liste(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        ui.add(egui::TextEdit::singleline(&mut self.ara).hint_text(tr!("🔍 Eklenti ara")).desired_width(f32::INFINITY));
        ui.add_space(4.0);
        // Eklenti kimliği -> (kurulu bilgisayar, eski sürümlü bilgisayar)
        let mut sayilar: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        let (son, yerel, isler) = {
            let b = lock_bilgi(&self.bilgi);
            (b.son.clone(), b.yerel.clone(), b.is.clone())
        };
        {
            let s = lock(sh);
            for c in s.clients.values() {
                for k in c.ext.info.eklentiler.iter().flatten() {
                    let n = sayilar.entry(katalog().iter().find(|e| e.id == k.id).map_or("", |e| e.id)).or_default();
                    n.0 += 1;
                    if son.get(&k.id).and_then(|r| r.as_ref().ok()).is_some_and(|s| is_newer(&s.surum, &k.surum)) {
                        n.1 += 1;
                    }
                }
            }
        }
        let ara = self.ara.trim().to_lowercase();
        let mut secilen = None;
        // (eklenti sırası, kaldır mı) — kartın sağ tık menüsünden
        let mut kart_eylem: Option<(usize, bool)> = None;
        egui::ScrollArea::vertical().id_salt("eklenti-liste-kaydir").auto_shrink([false, false]).show(ui, |ui| {
            let mut gorunen = 0;
            for (i, e) in katalog().iter().enumerate() {
                if !ara.is_empty() && !e.ad.to_lowercase().contains(&ara) && !i18n::t(e.aciklama).to_lowercase().contains(&ara) {
                    continue;
                }
                gorunen += 1;
                let (kurulu, eski) = sayilar.get(e.id).copied().unwrap_or_default();
                let secili = self.secili == i && self.yerel.secili.is_none();
                let fill = if secili { ui.visuals().selection.bg_fill.gamma_multiply(0.35) } else { ui.visuals().faint_bg_color };
                let kart = egui::Frame::group(ui.style()).fill(fill).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("🧩 {}", e.ad)).strong());
                        if matches!(isler.get(e.id), Some(Is::Suruyor(_))) {
                            ui.spinner();
                        }
                    });
                    let mut satir = Vec::new();
                    satir.push(match son.get(e.id) {
                        Some(Ok(s)) => format!("v{}", s.surum),
                        Some(Err(_)) => tr!("sürüm alınamadı").to_string(),
                        None => "…".to_string(),
                    });
                    satir.push(if kurulu == 0 { tr!("kurulu değil").to_string() } else { tr!("{n} bilgisayarda", n = kurulu) });
                    if let Some(Some(v)) = yerel.get(e.id) {
                        satir.push(tr!("burada v{surum}", surum = v));
                    }
                    ui.weak(satir.join(" · "));
                    if eski > 0 {
                        ui.colored_label(Color32::from_rgb(200, 120, 0), tr!("⬆ {n} bilgisayarda güncelleme var", n = eski));
                    }
                });
                let r = kart.response.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
                if r.clicked() && !secili {
                    secilen = Some(i);
                }
                // Sağ tık: tüm bilgisayarlarda güncelle / kaldır.
                let mesgul = matches!(isler.get(e.id), Some(Is::Suruyor(_)));
                r.context_menu(|ui| {
                    if ui.add_enabled(!mesgul && eski > 0, egui::Button::new(tr!("⬆ Güncellemesi olan {n} bilgisayarda güncelle", n = eski))).clicked() {
                        kart_eylem = Some((i, false));
                        ui.close_menu();
                    }
                    if ui.add_enabled(!mesgul && kurulu > 0, egui::Button::new(tr!("🗑 Kurulu olduğu {n} bilgisayardan kaldır…", n = kurulu))).clicked() {
                        kart_eylem = Some((i, true));
                        ui.close_menu();
                    }
                });
                ui.add_space(2.0);
            }
            gorunen += self.yerel.liste(ui, sh, &ara);
            if gorunen == 0 {
                ui.weak(tr!("Aramaya uyan eklenti yok."));
            }
        });
        if secilen.is_some() || kart_eylem.is_some() {
            self.yerel.secili = None;
        }
        if let Some(i) = secilen.or(kart_eylem.map(|(i, _)| i)).filter(|&i| i != self.secili) {
            self.secili = i;
            self.kaldir_onay = false;
            self.yerel_kaldir_onay = false;
            self.ayar_yukle(sh);
        }
        if let Some((_, kaldir)) = kart_eylem {
            let e = self.eklenti();
            let rows = Self::rows(sh, e);
            let son_surum = son.get(e.id).and_then(|r| r.as_ref().ok()).map(|s| s.surum.clone());
            let ey = if kaldir {
                Eylem::Kaldir(rows.iter().filter(|r| r.kurulu.is_some() && r.engel(e).is_none()).map(|r| r.id.clone()).collect())
            } else {
                Eylem::Kur(Self::eskiler(&rows, e, son_surum.as_deref()))
            };
            self.eylem_uygula(&ui.ctx().clone(), sh, ey, &rows, son_surum);
        }
    }

    /// Seçili eklentinin ayrıntısı: sürüm, bu bilgisayara kurulum, ayarlar ve öğrenci bilgisayarları.
    fn detay(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, sh: &SharedRef) {
        if self.yerel.secili.is_some() {
            self.yerel.detay(ui, ctx, sh);
            return;
        }
        {
            let e = self.eklenti();
            let (son, yerel, is) = {
                let b = lock_bilgi(&self.bilgi);
                (b.son.get(e.id).cloned(), b.yerel.get(e.id).cloned(), b.is.get(e.id).cloned().unwrap_or_default())
            };
            let calisiyor = matches!(is, Is::Suruyor(_));
            let son_surum = son.as_ref().and_then(|r| r.as_ref().ok()).map(|s| s.surum.clone());

            section(ui, e.ad, |ui| {
                ui.label(i18n::t(e.aciklama));
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr!("Son sürüm:"));
                    match &son {
                        None => {
                            ui.spinner();
                        }
                        Some(Ok(s)) => {
                            ui.strong(format!("v{}", s.surum));
                            ui.hyperlink_to(tr!("sürüm notları"), &s.sayfa);
                        }
                        Some(Err(er)) => {
                            ui.colored_label(Color32::from_rgb(190, 40, 40), format!("⚠ {er}"));
                        }
                    }
                    if ui.small_button("🔄").on_hover_text(tr!("Yeniden denetle")).clicked() {
                        lock_bilgi(&self.bilgi).son.clear();
                        self.denetle(Some(ctx));
                    }
                    ui.separator();
                    ui.label(tr!("Bu bilgisayarda:"));
                    match &yerel {
                        None => ui.spinner(),
                        Some(None) => ui.weak(tr!("kurulu değil")),
                        Some(Some(v)) => ui.strong(format!("v{v}")),
                    };
                });
                if e.sunucu_servisi.is_some() {
                    ui.horizontal_wrapped(|ui| {
                        let kurulu = matches!(yerel, Some(Some(_)));
                        let guncel = matches!((&yerel, &son_surum), (Some(Some(y)), Some(s)) if !is_newer(s, y));
                        let metin = if !kurulu {
                            tr!("💻 Bu bilgisayara sunucu olarak kur")
                        } else if guncel {
                            tr!("💻 Bu bilgisayarda yeniden kur")
                        } else {
                            tr!("💻 Bu bilgisayarda güncelle")
                        };
                        if ui
                            .add_enabled(!calisiyor && son_surum.is_some(), egui::Button::new(metin))
                            .on_hover_text(tr!("Eklentinin yönetim (sunucu) tarafını bu bilgisayara kurar; yönetici onayı istenir"))
                            .clicked()
                        {
                            let surum = son_surum.clone().unwrap_or_default();
                            let bilgi = self.bilgi.clone();
                            self.baslat(ctx, move |ilerleme| {
                                let r = crate::eklenti::bu_bilgisayara_kur(e, &surum, ilerleme);
                                lock_bilgi(&bilgi).yerel.insert(e.id.into(), crate::eklenti::yerel_surum(e));
                                r
                            });
                        }
                        if let Some(adres) = e.panel_adresi {
                            if ui.add_enabled(kurulu, egui::Button::new(tr!("🌐 Yönetim panelini aç"))).clicked() {
                                crate::update::open_url(adres);
                            }
                        }
                        if kurulu
                            && ui
                                .add_enabled(!calisiyor, egui::Button::new(RichText::new(tr!("🗑 Bu bilgisayardan kaldır")).color(Color32::from_rgb(180, 30, 30))))
                                .on_hover_text(tr!("Eklentinin yönetim (sunucu) tarafını bu bilgisayardan kaldırır; yönetici onayı istenir"))
                                .clicked()
                        {
                            self.yerel_kaldir_onay = true;
                        }
                    });
                    if self.yerel_kaldir_onay {
                        ui.horizontal_wrapped(|ui| {
                            ui.colored_label(Color32::from_rgb(180, 30, 30), tr!("{eklenti} bu bilgisayardan kaldırılsın mı?", eklenti = e.ad));
                            if ui.button(tr!("Evet, kaldır")).clicked() {
                                self.yerel_kaldir_onay = false;
                                let bilgi = self.bilgi.clone();
                                self.baslat(ctx, move |ilerleme| {
                                    let r = crate::eklenti::bu_bilgisayardan_kaldir(e, ilerleme);
                                    lock_bilgi(&bilgi).yerel.insert(e.id.into(), crate::eklenti::yerel_surum(e));
                                    r
                                });
                            }
                            if ui.button(tr!("Vazgeç")).clicked() {
                                self.yerel_kaldir_onay = false;
                            }
                        });
                    }
                }
            });

            if e.eslestirme {
                section(ui, tr!("Öğrenci bilgisayarlarına verilecek ayarlar"), |ui| {
                    egui::Grid::new("eklenti-ayar").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                        ui.label(tr!("Kanal kodu:"));
                        ui.add(egui::TextEdit::singleline(&mut self.ayar.kod).desired_width(ui.available_width().clamp(200.0, 520.0)))
                            .on_hover_text(tr!("{eklenti} yönetim panelinin ayarlarında görünen kanal kodu", eklenti = e.ad));
                        ui.end_row();
                        ui.label(tr!("Grup:"));
                        ui.add(egui::TextEdit::singleline(&mut self.ayar.grup).desired_width(200.0).hint_text(tr!("boş: KilitX grubu")));
                        ui.end_row();
                        ui.label("");
                        ui.checkbox(&mut self.ayar.tam_ekran, tr!("📺 Tam ekran göster (kiosk): oturum açılınca ekranda yalnızca {eklenti} görünür", eklenti = e.ad));
                        ui.end_row();
                    });
                    ui.weak(tr!(
                        "Ekran adı olarak bilgisayarın adı kullanılır. Kod boşsa kurulumda eşleştirme yapılmaz; \
                         \"Ayarları uygula\" yalnızca grup ve tam ekran ayarını değiştirir."
                    ));
                });
            }

            let rows = Self::rows(sh, e);
            ui.horizontal(|ui| {
                if ui.button(tr!("☑ Uygun olanları seç")).clicked() {
                    self.selected = rows.iter().filter(|r| r.engel(e).is_none()).map(|r| r.id.clone()).collect();
                }
                if ui.button(tr!("☑ Kurulu olanları seç")).clicked() {
                    self.selected = rows.iter().filter(|r| r.kurulu.is_some() && r.engel(e).is_none()).map(|r| r.id.clone()).collect();
                }
                if ui.add_enabled(son_surum.is_some(), egui::Button::new(tr!("☑ Güncellemesi olanları seç"))).clicked() {
                    self.selected = Self::eskiler(&rows, e, son_surum.as_deref());
                }
                if ui.button(tr!("☐ Seçimi temizle")).clicked() {
                    self.selected.clear();
                }
            });
            let mut eylem = None;
            egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                egui::Grid::new("eklenti-pc").striped(true).num_columns(4).spacing([14.0, 5.0]).show(ui, |ui| {
                    ui.strong(tr!("Bilgisayar"));
                    ui.strong(tr!("Platform"));
                    ui.strong(e.ad);
                    ui.strong(tr!("Durum"));
                    ui.end_row();
                    for r in &rows {
                        let engel = r.engel(e);
                        let mut on = self.selected.contains(&r.id);
                        let cb = ui.add_enabled(engel.is_none(), egui::Checkbox::new(&mut on, &r.hostname));
                        if cb.changed() {
                            if on {
                                self.selected.insert(r.id.clone());
                            } else {
                                self.selected.remove(&r.id);
                            }
                        }
                        // Sağ tık: yalnızca bu bilgisayarda kur / güncelle / kaldır.
                        if engel.is_none() {
                            cb.on_hover_text(tr!("Sağ tık: bu bilgisayarda kur, güncelle ya da kaldır")).context_menu(|ui| {
                                let tek = || BTreeSet::from([r.id.clone()]);
                                let metin = match (&r.kurulu, &son_surum) {
                                    (Some(k), Some(s)) if is_newer(s, &k.surum) => tr!("⬆ Güncelle (v{surum})", surum = s),
                                    (Some(_), _) => tr!("⬇ Yeniden kur").into(),
                                    (None, _) => tr!("⬇ Kur").into(),
                                };
                                if ui.add_enabled(!calisiyor && son_surum.is_some(), egui::Button::new(metin)).clicked() {
                                    eylem = Some(Eylem::Kur(tek()));
                                    ui.close_menu();
                                }
                                if ui.add_enabled(!calisiyor && r.kurulu.is_some(), egui::Button::new(tr!("🗑 Kaldır…"))).clicked() {
                                    eylem = Some(Eylem::Kaldir(tek()));
                                    ui.close_menu();
                                }
                            });
                        }
                        ui.label(if r.platform.is_empty() { "-".to_string() } else { platform_label(&r.platform).to_string() });
                        match &r.kurulu {
                            None if r.destek => ui.weak(tr!("kurulu değil")),
                            None => ui.weak("-"),
                            Some(k) => {
                                let mut t = format!("v{}", k.surum);
                                if son_surum.as_ref().is_some_and(|s| is_newer(s, &k.surum)) {
                                    t.push_str(" ⬆");
                                }
                                t.push_str(" · ");
                                t.push_str(&if !k.eslesmis {
                                    tr!("eşleşmemiş").to_string()
                                } else if k.tam_ekran {
                                    tr!("📺 kiosk").to_string()
                                } else {
                                    tr!("arka planda").to_string()
                                });
                                if !k.grup.is_empty() {
                                    t.push_str(&format!(" · {}", k.grup));
                                }
                                ui.label(t)
                            }
                        };
                        match (&r.durum, engel) {
                            (Some(st), _) if !st.done => ui.label(format!("⏳ {}", st.message)),
                            (Some(st), _) if !st.ok => ui.colored_label(Color32::from_rgb(190, 40, 40), format!("⚠ {}", st.message)),
                            (Some(st), _) => ui.label(format!("✔ {}", st.message)),
                            (None, Some(b)) => ui.weak(i18n::t(b)),
                            (None, None) => ui.weak(""),
                        };
                        ui.end_row();
                    }
                });
            });
            if let Some(ey) = eylem {
                self.eylem_uygula(ctx, sh, ey, &rows, son_surum.clone());
            }
            ui.separator();
            let secili = self.selected.iter().filter(|id| rows.iter().any(|r| &r.id == *id && r.engel(e).is_none())).count();
            ui.horizontal_wrapped(|ui| {
                let hazir = !calisiyor && secili > 0;
                let kur_metni = match &son_surum {
                    Some(s) => tr!("⬇ Kur / güncelle (v{surum})", surum = s),
                    None => tr!("⬇ Kur / güncelle").into(),
                };
                if ui.add_enabled(hazir && son_surum.is_some(), egui::Button::new(RichText::new(kur_metni).strong())).clicked() {
                    self.kur(ctx, sh, son_surum.clone().unwrap_or_default(), &rows);
                }
                if e.eslestirme && ui.add_enabled(hazir, egui::Button::new(tr!("⚙ Ayarları uygula"))).clicked() {
                    self.gonder(ctx, sh, false);
                }
                if ui.add_enabled(hazir, egui::Button::new(RichText::new(tr!("🗑 Kaldır")).color(Color32::from_rgb(180, 30, 30)))).clicked() {
                    self.kaldir_onay = true;
                }
                ui.weak(tr!("{n} bilgisayar seçili", n = secili));
            });
            if secili == 0 && !self.kaldir_onay {
                ui.weak(tr!(
                    "Kurmak, güncellemek ya da kaldırmak için listeden bilgisayar seçin veya bir bilgisayara sağ tıklayın. \
                     Soldaki eklentiye sağ tıklayarak tüm bilgisayarlarda güncelleyebilir ya da kaldırabilirsiniz."
                ));
            }
            if self.kaldir_onay {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(
                        Color32::from_rgb(180, 30, 30),
                        tr!("{eklenti} seçilen {n} bilgisayardan kaldırılsın mı? Ayarları da silinir.", eklenti = e.ad, n = secili),
                    );
                    if ui.button(tr!("Evet, kaldır")).clicked() {
                        self.kaldir_onay = false;
                        self.gonder(ctx, sh, true);
                    }
                    if ui.button(tr!("Vazgeç")).clicked() {
                        self.kaldir_onay = false;
                    }
                });
            }
            match &is {
                Is::Bos => {}
                Is::Suruyor(m) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(m);
                    });
                }
                Is::Bitti(true, m) => {
                    ui.colored_label(Color32::from_rgb(30, 130, 60), format!("✔ {m}"));
                }
                Is::Bitti(false, m) => {
                    ui.colored_label(Color32::from_rgb(190, 40, 40), format!("⚠ {m}"));
                }
            }
            if e.android.is_some() {
                ui.add_space(8.0);
                self.android_bolumu(ui, ctx, sh, e, son_surum, calisiyor);
            }
        }
    }

    // ------------------------------------------------------------ Android ekranlar

    fn android_bolumu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, sh: &SharedRef, e: &'static Eklenti, son: Option<String>, calisiyor: bool) {
        section(ui, tr!("📱 Android ekranlar (TV kutusu, akıllı TV, tablet)"), |ui| {
            ui.weak(tr!(
                "Android'de KilitX servisi çalışmaz; {eklenti} uygulaması iki yolla kurulur. Kanal kodu ve grup yukarıdaki \
                 ayarlardan alınır.",
                eklenti = e.ad
            ));
            ui.add_space(4.0);
            ui.strong(tr!("1. İndirme adresi (her cihazda)"));
            let adres = self.android.sunucu.lock().unwrap_or_else(|er| er.into_inner()).as_ref().map(|s| s.adres.clone());
            match &adres {
                None => {
                    ui.weak(tr!(
                        "İmzası doğrulanmış uygulama bu bilgisayardan yerel ağa sunulur. Cihazın tarayıcısında adresi açın ya da QR \
                         kodunu okutun, indirip kurun (\"bilinmeyen kaynaklar\" izni istenir)."
                    ));
                    let metin = match &son {
                        Some(s) => tr!("📲 İndirme adresini aç (v{surum})", surum = s),
                        None => tr!("📲 İndirme adresini aç").into(),
                    };
                    if ui.add_enabled(!calisiyor && son.is_some(), egui::Button::new(metin)).clicked() {
                        let surum = son.clone().unwrap_or_default();
                        let sunucu = self.android.sunucu.clone();
                        self.baslat(ctx, move |ilerleme| {
                            let apk = Self::apk_hazirla(e, &surum, ilerleme)?;
                            let ad = e.dosya(kilitx_common::eklenti::ANDROID).unwrap_or_default();
                            let s = crate::android::apk_sun(apk, &ad, &format!("{} {surum}", e.ad))?;
                            let m = tr!("Uygulama {adres} adresinden indirilebilir.", adres = s.adres).to_string();
                            *sunucu.lock().unwrap_or_else(|er| er.into_inner()) = Some(s);
                            Ok(m)
                        });
                    }
                }
                Some(adres) => {
                    if self.android.qr.as_ref().is_none_or(|(a, _)| a != adres) {
                        self.android.qr = crate::win_keys::qr_texture(ctx, adres, "").map(|(t, _)| (adres.clone(), t));
                    }
                    ui.horizontal(|ui| {
                        if let Some((_, t)) = &self.android.qr {
                            ui.add(egui::Image::new(t).fit_to_exact_size(egui::vec2(150.0, 150.0)));
                        }
                        ui.vertical(|ui| {
                            ui.label(RichText::new(adres).monospace().size(16.0));
                            ui.horizontal(|ui| {
                                if ui.button(tr!("📋 Kopyala")).clicked() {
                                    ui.ctx().copy_text(adres.clone());
                                }
                                if ui.button(tr!("⏹ Kapat")).clicked() {
                                    *self.android.sunucu.lock().unwrap_or_else(|er| er.into_inner()) = None;
                                    self.android.qr = None;
                                }
                            });
                            ui.weak(tr!(
                                "Kurduktan sonra uygulamayı açın: eşleşmemiş ekran, kodu bir bilgisayardan yapıştırmak için kendi \
                                 adresini gösterir. Açılışta doğrudan pano gelsin diye cihazın ayarlarında ana ekran (Home) \
                                 uygulaması olarak seçin. Adres bu pencere açıkken çalışır."
                            ));
                        });
                    });
                }
            }

            ui.add_space(6.0);
            ui.strong(tr!("2. Ağ üzerinden uzaktan yönetim (ADB)"));
            ui.weak(tr!(
                "Cihazda bir kez: Ayarlar → Cihaz hakkında → Yapı numarasına 7 kez dokunun, Geliştirici seçenekleri → \
                 \"Ağ üzerinden hata ayıklama\" (ADB) açın. İlk bağlantıda cihazın ekranında çıkan onayı \"bu bilgisayara her \
                 zaman izin ver\" ile verin. Sonra kurulum, güncelleme, eşleştirme ve kaldırma buradan yapılır."
            ));
            self.android_liste(ui, ctx, sh, e, son, calisiyor);
        });
    }

    /// APK'yı indirir ve doğrular (zaten doğruysa yeniden indirmez).
    fn apk_hazirla(e: &'static Eklenti, surum: &str, ilerleme: &dyn Fn(String)) -> Result<std::path::PathBuf, String> {
        let p = kilitx_common::eklenti::ANDROID.to_string();
        crate::eklenti::hazirla(e, surum, std::slice::from_ref(&p), ilerleme)?
            .into_iter()
            .next()
            .map(|(_, yol)| yol)
            .ok_or_else(|| tr!("{eklenti} için Android uygulaması yok.", eklenti = e.ad).to_string())
    }

    fn android_satir_is(satirlar: &Arc<Mutex<BTreeMap<String, AndroidSatir>>>, adres: &str, is: Is, ctx: &egui::Context) {
        satirlar.lock().unwrap_or_else(|e| e.into_inner()).entry(adres.to_string()).or_default().is = is;
        ctx.request_repaint();
    }

    /// Cihazların durumunu ADB ile arka planda öğrenir.
    fn android_denetle(&self, ctx: &egui::Context, e: &'static Eklenti, adresler: Vec<String>) {
        let Some(a) = e.android.as_ref() else { return };
        for adres in adresler {
            let (satirlar, ctx) = (self.android.satirlar.clone(), ctx.clone());
            Self::android_satir_is(&satirlar, &adres, Is::Suruyor(tr!("Bağlanılıyor…").into()), &ctx);
            std::thread::spawn(move || {
                let d = crate::android::durum(&adres, a);
                let mut m = satirlar.lock().unwrap_or_else(|er| er.into_inner());
                let s = m.entry(adres).or_default();
                s.is = match &d {
                    Ok(_) => Is::Bos,
                    Err(er) => Is::Bitti(false, er.clone()),
                };
                s.durum = Some(d);
                ctx.request_repaint();
            });
        }
    }

    /// Seçili cihazlara kurar / günceller ya da kaldırır.
    fn android_islem(&self, ctx: &egui::Context, sh: &SharedRef, e: &'static Eklenti, surum: Option<String>, kaldir: bool) {
        let Some(a) = e.android.as_ref() else { return };
        let cihazlar: Vec<crate::android::AndroidCihaz> =
            lock(sh).data.android_cihazlari.iter().filter(|c| self.android.secili.contains(&c.adres)).cloned().collect();
        if cihazlar.is_empty() {
            return;
        }
        let ayar = self.ayar.clone();
        let ana_ekran = !self.android.ana_ekran_degil;
        let (satirlar, ctx, sh) = (self.android.satirlar.clone(), ctx.clone(), sh.clone());
        if !kaldir {
            self.ayar_kaydet(&sh);
        }
        for c in &cihazlar {
            Self::android_satir_is(&satirlar, &c.adres, Is::Suruyor(tr!("Hazırlanıyor…").into()), &ctx);
        }
        std::thread::spawn(move || {
            let apk = if kaldir {
                None
            } else {
                let ilk = cihazlar[0].adres.clone();
                let ilerleme = |m: String| Self::android_satir_is(&satirlar, &ilk, Is::Suruyor(m), &ctx);
                match Self::apk_hazirla(e, surum.as_deref().unwrap_or_default(), &ilerleme) {
                    Ok(p) => Some(p),
                    Err(er) => {
                        for c in &cihazlar {
                            Self::android_satir_is(&satirlar, &c.adres, Is::Bitti(false, er.clone()), &ctx);
                        }
                        return;
                    }
                }
            };
            for c in cihazlar {
                let (satirlar, ctx, apk, ayar, sh) = (satirlar.clone(), ctx.clone(), apk.clone(), ayar.clone(), sh.clone());
                std::thread::spawn(move || {
                    let ilerleme = |m: String| Self::android_satir_is(&satirlar, &c.adres, Is::Suruyor(m), &ctx);
                    let sonuc = match &apk {
                        None => crate::android::kaldir(&c.adres, a),
                        Some(apk) => {
                            let ad = if c.ad.trim().is_empty() { c.adres.clone() } else { c.ad.trim().to_string() };
                            crate::android::kur(&c.adres, e, apk, &ayar, &ad, ana_ekran, &ilerleme)
                        }
                    };
                    let ne = if apk.is_none() { tr!("kaldırma") } else { tr!("kurulum") };
                    lock(&sh).log(tr!("📱 {cihaz}: {eklenti} {islem}: {sonuc}", cihaz = c.adres, eklenti = e.ad, islem = ne, sonuc = sonuc.clone().unwrap_or_else(|x| x)));
                    Self::android_satir_is(&satirlar, &c.adres, Is::Bitti(sonuc.is_ok(), sonuc.unwrap_or_else(|x| x)), &ctx);
                    // Yeni sürümü göster.
                    let d = crate::android::durum(&c.adres, a);
                    satirlar.lock().unwrap_or_else(|er| er.into_inner()).entry(c.adres).or_default().durum = Some(d);
                    ctx.request_repaint();
                });
            }
        });
    }

    fn android_liste(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, sh: &SharedRef, e: &'static Eklenti, son: Option<String>, calisiyor: bool) {
        // Cihaz ekle
        ui.horizontal_wrapped(|ui| {
            ui.label(tr!("IP adresi:"));
            ui.add(egui::TextEdit::singleline(&mut self.android.yeni_adres).desired_width(150.0).hint_text("192.168.1.50"));
            ui.label(tr!("Ekran adı:"));
            ui.add(egui::TextEdit::singleline(&mut self.android.yeni_ad).desired_width(150.0).hint_text(tr!("ör. Kantin TV")));
            let gecerli = crate::android::adres_coz(&self.android.yeni_adres).is_ok();
            if ui.add_enabled(gecerli, egui::Button::new(tr!("➕ Ekle"))).clicked() {
                let adres = self.android.yeni_adres.trim().to_string();
                {
                    let mut s = lock(sh);
                    if !s.data.android_cihazlari.iter().any(|c| c.adres == adres) {
                        s.data.android_cihazlari.push(crate::android::AndroidCihaz { adres: adres.clone(), ad: self.android.yeni_ad.trim().to_string() });
                        s.save();
                    }
                }
                self.android.secili.insert(adres.clone());
                self.android_denetle(ctx, e, vec![adres]);
                self.android.yeni_adres.clear();
                self.android.yeni_ad.clear();
            }
        });
        let cihazlar = lock(sh).data.android_cihazlari.clone();
        if cihazlar.is_empty() {
            ui.weak(tr!("Henüz Android cihaz eklenmedi."));
            return;
        }
        let satirlar = self.android.satirlar.lock().unwrap_or_else(|er| er.into_inner()).clone();
        let mut cikar = None;
        egui::Grid::new("eklenti-android").striped(true).num_columns(5).spacing([14.0, 5.0]).show(ui, |ui| {
            ui.strong(tr!("Ekran"));
            ui.strong(tr!("Adres"));
            ui.strong(tr!("Cihaz"));
            ui.strong(e.ad);
            ui.strong(tr!("Durum"));
            ui.end_row();
            for c in &cihazlar {
                let s = satirlar.get(&c.adres).cloned().unwrap_or_default();
                let mut on = self.android.secili.contains(&c.adres);
                let ad = if c.ad.is_empty() { "-" } else { c.ad.as_str() };
                if ui.checkbox(&mut on, ad).changed() {
                    if on {
                        self.android.secili.insert(c.adres.clone());
                    } else {
                        self.android.secili.remove(&c.adres);
                    }
                }
                ui.label(&c.adres).context_menu(|ui| {
                    if ui.button(tr!("✖ Listeden çıkar")).clicked() {
                        cikar = Some(c.adres.clone());
                        ui.close_menu();
                    }
                });
                match &s.durum {
                    Some(Ok(d)) => ui.label(format!("{} · Android {}", d.model, d.android)),
                    _ => ui.weak("-"),
                };
                match &s.durum {
                    Some(Ok(d)) => match &d.kurulu {
                        None => ui.weak(tr!("kurulu değil")),
                        Some(v) => {
                            let eski = son.as_ref().is_some_and(|s| is_newer(s, v));
                            ui.label(format!("v{v}{}", if eski { " ⬆" } else { "" }))
                        }
                    },
                    _ => ui.weak("-"),
                };
                match &s.is {
                    Is::Bos => ui.weak(""),
                    Is::Suruyor(m) => ui.label(format!("⏳ {m}")),
                    Is::Bitti(true, m) => ui.label(format!("✔ {m}")),
                    Is::Bitti(false, m) => ui.colored_label(Color32::from_rgb(190, 40, 40), format!("⚠ {m}")),
                };
                ui.end_row();
            }
        });
        if let Some(adres) = cikar {
            let mut s = lock(sh);
            s.data.android_cihazlari.retain(|c| c.adres != adres);
            s.save();
            self.android.secili.remove(&adres);
        }
        let secili = cihazlar.iter().filter(|c| self.android.secili.contains(&c.adres)).count();
        let mesgul = calisiyor || satirlar.values().any(|s| matches!(s.is, Is::Suruyor(_)));
        ui.checkbox(&mut self.android.ana_ekran_degil, tr!("Ana ekran (Home) uygulaması yapma"))
            .on_hover_text(tr!("Varsayılan: kurulumda ana ekran uygulaması yapılır; cihaz açılınca doğrudan pano gelir"));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr!("☑ Hepsini seç")).clicked() {
                self.android.secili = cihazlar.iter().map(|c| c.adres.clone()).collect();
            }
            if ui.add_enabled(!mesgul, egui::Button::new(tr!("🔄 Durumu yenile"))).clicked() {
                self.android_denetle(ctx, e, cihazlar.iter().map(|c| c.adres.clone()).collect());
            }
            let kur_metni = match &son {
                Some(s) => tr!("⬇ Kur / güncelle (v{surum})", surum = s),
                None => tr!("⬇ Kur / güncelle").into(),
            };
            if ui.add_enabled(!mesgul && secili > 0 && son.is_some(), egui::Button::new(RichText::new(kur_metni).strong())).clicked() {
                self.android_islem(ctx, sh, e, son.clone(), false);
            }
            if ui.add_enabled(!mesgul && secili > 0, egui::Button::new(RichText::new(tr!("🗑 Kaldır")).color(Color32::from_rgb(180, 30, 30)))).clicked() {
                self.android.kaldir_onay = true;
            }
            ui.weak(tr!("{n} cihaz seçili", n = secili));
        });
        if self.android.kaldir_onay {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(Color32::from_rgb(180, 30, 30), tr!("{eklenti} seçilen {n} Android cihazdan kaldırılsın mı?", eklenti = e.ad, n = secili));
                if ui.button(tr!("Evet, kaldır")).clicked() {
                    self.android.kaldir_onay = false;
                    self.android_islem(ctx, sh, e, None, true);
                }
                if ui.button(tr!("Vazgeç")).clicked() {
                    self.android.kaldir_onay = false;
                }
            });
        }
    }
}
