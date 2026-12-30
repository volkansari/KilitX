//! Eklentiler penceresinin, bilgisayarların eklenti klasörüne kurulan eklentiler (ör. AKAC anfi) bölümü:
//! kitaplığa ekleme, seçilen bilgisayarlara uzaktan kurma ve silme. Kurulu eklentinin çalışıp çalışmayacağı
//! Ayarlar → Bilgisayarlar sekmesinden seçilir.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText};
use kilitx_common::models::YerelEklenti;
use kilitx_common::release::{is_newer, platform_label};
use kilitx_common::yerel_eklenti::{windows_programi, YerelIslem};
use kilitx_common::{i18n, tr, tr_noop};

use crate::state::{lock, SharedRef, UpdateState};
use crate::widgets::section;

const KIRMIZI: Color32 = Color32::from_rgb(190, 40, 40);

/// Kitaplıktaki eklenti
#[derive(Clone)]
struct Kayit {
    ozet: YerelEklenti,
    windows: bool,
    /// KilitX ile gelen: listeden silinemez
    hazir: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Onay {
    /// Seçilen bilgisayarlardan silme
    Bilgisayar,
    /// Panelin kitaplığından silme
    Kitaplik,
}

#[derive(Clone, Default)]
enum Is {
    #[default]
    Bos,
    Suruyor,
    Bitti(bool, String),
}

#[derive(Default)]
pub struct YerelUi {
    /// Ayrıntısı gösterilen eklentinin kimliği
    pub secili: Option<String>,
    kitaplik: Vec<Kayit>,
    secim: BTreeSet<String>,
    onay: Option<Onay>,
    is: Arc<Mutex<Is>>,
}

struct Satir {
    id: String,
    ad: String,
    online: bool,
    platform: String,
    destek: bool,
    kurulu: Option<YerelEklenti>,
    kapali: bool,
    durum: Option<UpdateState>,
}

impl Satir {
    /// Uzaktan işlem yapılamıyorsa nedeni (çevrilmemiş kaynak metin).
    fn engel(&self) -> Option<&'static str> {
        if !self.online {
            Some(tr_noop!("Çevrimdışı"))
        } else if !self.destek {
            Some(tr_noop!("KilitX eski sürüm ya da servis çalışmıyor; önce güncelleyin"))
        } else {
            None
        }
    }

    fn kurulabilir(&self, k: &Kayit) -> bool {
        self.engel().is_none() && self.platform.starts_with("windows") == k.windows
    }
}

fn satirlar(sh: &SharedRef, eklenti: &str) -> Vec<Satir> {
    let s = lock(sh);
    let mut v: Vec<Satir> = s
        .clients
        .values()
        .map(|c| {
            let bilinen = || s.data.known.get(&c.id).map(|k| k.yerel_eklentiler.clone());
            let kurulu = c.ext.info.yerel_eklentiler.clone().or_else(bilinen).unwrap_or_default();
            Satir {
                id: c.id.clone(),
                ad: c.hostname.clone(),
                online: c.online,
                platform: c.ext.info.platform.clone(),
                destek: c.ext.info.yerel_kurulum && c.ext.info.service_pub.len() == 32,
                kurulu: kurulu.into_iter().find(|e| e.id == eklenti),
                kapali: s.data.client_settings.get(&c.id).is_some_and(|a| a.kapali_eklentiler.contains(eklenti)),
                durum: c.ext.eklenti.get(&format!("yerel:{eklenti}")).cloned(),
            }
        })
        .collect();
    v.sort_by_key(|r| (!r.online, r.ad.to_lowercase()));
    v
}

impl YerelUi {
    /// Kitaplığı diskten yeniden okur.
    pub fn yenile(&mut self) {
        self.onay = None;
        self.kitaplik = crate::yerel_eklenti::kitaplik()
            .into_iter()
            .map(|(e, hazir)| Kayit { ozet: e.ozet(), windows: windows_programi(&e.tanim.program), hazir })
            .collect();
    }

    fn mesaj(&self) -> Is {
        self.is.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn yaz(&self, r: Result<String, String>) {
        *self.is.lock().unwrap_or_else(|e| e.into_inner()) = match r {
            Ok(m) => Is::Bitti(true, m),
            Err(m) => Is::Bitti(false, m),
        };
    }

    /// Soldaki listede kartlar ve ekleme düğmesi. Dönen: görünen kart sayısı
    pub fn liste(&mut self, ui: &mut egui::Ui, sh: &SharedRef, ara: &str) -> usize {
        // Kitaplıkta olmayan ama bilgisayarlarda kurulu eklentiler de listelenir: uzaktan silinebilsin.
        let mut hepsi: BTreeMap<String, (YerelEklenti, usize)> =
            self.kitaplik.iter().map(|k| (k.ozet.id.clone(), (k.ozet.clone(), 0))).collect();
        {
            let s = lock(sh);
            for c in s.clients.values() {
                let bilinen = s.data.known.get(&c.id).map(|k| &k.yerel_eklentiler);
                for e in c.ext.info.yerel_eklentiler.as_ref().or(bilinen).into_iter().flatten() {
                    hepsi.entry(e.id.clone()).or_insert_with(|| (e.clone(), 0)).1 += 1;
                }
            }
        }
        if self.secili.as_ref().is_some_and(|id| !hepsi.contains_key(id)) {
            self.secili = None;
        }
        ui.add_space(6.0);
        let mut gorunen = 0;
        for (id, (e, kurulu)) in &hepsi {
            if !ara.is_empty() && !e.ad.to_lowercase().contains(ara) && !e.aciklama.to_lowercase().contains(ara) {
                continue;
            }
            gorunen += 1;
            let secili = self.secili.as_ref() == Some(id);
            let fill = if secili { ui.visuals().selection.bg_fill.gamma_multiply(0.35) } else { ui.visuals().faint_bg_color };
            let kart = egui::Frame::group(ui.style()).fill(fill).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(format!("🧩 {}", e.ad)).strong());
                let surum = if e.surum.is_empty() { String::new() } else { format!("v{} · ", e.surum) };
                let nerede = if *kurulu == 0 { tr!("kurulu değil").to_string() } else { tr!("{n} bilgisayarda", n = kurulu) };
                ui.weak(format!("{surum}{nerede}"));
            });
            let r = kart.response.interact(egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            if r.clicked() && !secili {
                self.secili = Some(id.clone());
                self.secim.clear();
                self.onay = None;
                *self.is.lock().unwrap_or_else(|e| e.into_inner()) = Is::Bos;
            }
            ui.add_space(2.0);
        }
        if ui
            .button(tr!("➕ Eklenti ekle…"))
            .on_hover_text(tr!("Eklentinin eklenti.json dosyasını ya da tek başına bir programı seçin. Yalnızca güvendiğiniz programları ekleyin."))
            .clicked()
        {
            let sec = rfd::FileDialog::new().set_title(tr!("Eklenti seçin"));
            #[cfg(windows)]
            let sec = sec.add_filter(tr!("Eklenti"), &["json", "exe"]);
            if let Some(p) = sec.pick_file() {
                let r = crate::yerel_eklenti::ekle(&p);
                self.yenile();
                self.yaz(r.map(|ad| tr!("{eklenti} listeye eklendi. Soldan seçip bilgisayarlara kurabilirsiniz.", eklenti = ad)));
            }
        }
        if self.secili.is_none() {
            self.mesaj_ui(ui);
        }
        gorunen
    }

    fn mesaj_ui(&self, ui: &mut egui::Ui) {
        match self.mesaj() {
            Is::Bos => {}
            Is::Suruyor => {
                ui.spinner();
            }
            Is::Bitti(true, m) => {
                ui.colored_label(Color32::from_rgb(30, 130, 60), format!("✔ {m}"));
            }
            Is::Bitti(false, m) => {
                ui.colored_label(KIRMIZI, format!("⚠ {m}"));
            }
        }
    }

    /// Kurma (`kur`) ya da silme komutunu gönderir. Dosyaların özeti arka planda çıkarılır.
    fn gonder(&mut self, ctx: &egui::Context, sh: &SharedRef, id: &str, ad: &str, ids: Vec<String>, kur: bool) {
        *self.is.lock().unwrap_or_else(|e| e.into_inner()) = Is::Suruyor;
        let (is, ctx, sh, id, ad) = (self.is.clone(), ctx.clone(), sh.clone(), id.to_string(), ad.to_string());
        std::thread::spawn(move || {
            let islem = if kur { crate::yerel_eklenti::hazirla(&id) } else { Ok(YerelIslem::Sil) };
            let sonuc = islem.and_then(|islem| {
                let mut s = lock(&sh);
                let (n, atlanan) = s.yerel_eklenti_komutu(&ids, &id, &islem);
                let ne = if kur { tr!("kurma") } else { tr!("kaldırma") };
                s.log(tr!("🧩 {n} bilgisayara {eklenti} {islem} komutu gönderildi", n = n, eklenti = ad, islem = ne));
                let mut m = tr!("Komut {n} bilgisayara gönderildi; ilerleme listede görünür.", n = n).to_string();
                if !atlanan.is_empty() {
                    m.push_str(&format!("\n{}: {}", tr!("Gönderilemeyenler"), atlanan.join(", ")));
                }
                if n == 0 {
                    Err(m)
                } else {
                    Ok(m)
                }
            });
            *is.lock().unwrap_or_else(|e| e.into_inner()) = match sonuc {
                Ok(m) => Is::Bitti(true, m),
                Err(m) => Is::Bitti(false, m),
            };
            ctx.request_repaint();
        });
    }

    /// Seçili eklentinin ayrıntısı ve bilgisayarlar.
    pub fn detay(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, sh: &SharedRef) {
        let Some(id) = self.secili.clone() else { return };
        let kayit = self.kitaplik.iter().find(|k| k.ozet.id == id).cloned();
        let rows = satirlar(sh, &id);
        let Some(e) = kayit.as_ref().map(|k| k.ozet.clone()).or_else(|| rows.iter().find_map(|r| r.kurulu.clone())) else {
            self.secili = None;
            return;
        };
        let calisiyor = matches!(self.mesaj(), Is::Suruyor);
        section(ui, &e.ad, |ui| {
            if !e.aciklama.is_empty() {
                ui.label(&e.aciklama);
            }
            if e.zil {
                ui.label(tr!("🔔 Zil çalınca çalışır"));
            }
            if !e.surum.is_empty() {
                ui.label(tr!("Sürüm {surum}", surum = e.surum));
            }
            match &kayit {
                None => {
                    ui.weak(tr!("Bu eklenti panelin listesinde yok; bilgisayarlardan yalnızca silinebilir."));
                }
                Some(k) if !k.hazir => {
                    if self.onay == Some(Onay::Kitaplik) {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr!("Listeden silinsin mi? Bilgisayarlarda kurulu olan kalır."));
                            if ui.button(tr!("Evet, sil")).clicked() {
                                let r = crate::yerel_eklenti::cikar(&id);
                                self.yenile();
                                self.yaz(r.map(|ad| tr!("{eklenti} listeden silindi.", eklenti = ad)));
                            }
                            if ui.button(tr!("Vazgeç")).clicked() {
                                self.onay = None;
                            }
                        });
                    } else if ui.small_button(tr!("🗑 Listeden sil")).clicked() {
                        self.onay = Some(Onay::Kitaplik);
                    }
                }
                Some(_) => {}
            }
        });
        ui.weak(tr!("Kurulu eklentinin bir bilgisayarda çalışıp çalışmayacağını Ayarlar → Bilgisayarlar sekmesinden seçebilirsiniz."));

        // Eklentisi olan ya da kurulabilecek bilgisayarlar seçilebilir.
        let secilebilir = |r: &Satir| r.engel().is_none() && (r.kurulu.is_some() || kayit.as_ref().is_some_and(|k| r.kurulabilir(k)));
        ui.horizontal(|ui| {
            if ui.button(tr!("☑ Kurulu olanları seç")).clicked() {
                self.secim = rows.iter().filter(|r| r.kurulu.is_some() && secilebilir(r)).map(|r| r.id.clone()).collect();
            }
            if ui.button(tr!("☐ Seçimi temizle")).clicked() {
                self.secim.clear();
            }
        });
        egui::ScrollArea::vertical().id_salt("yerel-eklenti-pc-kaydir").max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("yerel-eklenti-pc").striped(true).num_columns(4).spacing([14.0, 5.0]).show(ui, |ui| {
                ui.strong(tr!("Bilgisayar"));
                ui.strong(tr!("Platform"));
                ui.strong(&e.ad);
                ui.strong(tr!("Durum"));
                ui.end_row();
                for r in &rows {
                    let mut on = self.secim.contains(&r.id);
                    if ui.add_enabled(secilebilir(r), egui::Checkbox::new(&mut on, &r.ad)).changed() {
                        if on {
                            self.secim.insert(r.id.clone());
                        } else {
                            self.secim.remove(&r.id);
                        }
                    }
                    ui.label(if r.platform.is_empty() { "-" } else { platform_label(&r.platform) });
                    match &r.kurulu {
                        None => ui.weak(tr!("kurulu değil")),
                        Some(k) => {
                            let mut t = if k.surum.is_empty() { tr!("kurulu").to_string() } else { format!("v{}", k.surum) };
                            if kayit.is_some() && is_newer(&e.surum, &k.surum) {
                                t.push_str(" ⬆");
                            }
                            if r.kapali {
                                t.push_str(" · ");
                                t.push_str(tr!("panelden kapatılmış"));
                            }
                            ui.label(t)
                        }
                    };
                    match (&r.durum, r.engel()) {
                        (Some(st), _) if !st.done => ui.label(format!("⏳ {}", st.message)),
                        (Some(st), _) if !st.ok => ui.colored_label(KIRMIZI, format!("⚠ {}", st.message)),
                        (Some(st), _) => ui.label(format!("✔ {}", st.message)),
                        (None, Some(b)) => ui.weak(i18n::t(b)),
                        (None, None) if !secilebilir(r) => ui.weak(tr!("Bu platform için yok")),
                        (None, None) => ui.weak(""),
                    };
                    ui.end_row();
                }
            });
        });
        ui.separator();
        let secilen = |f: &dyn Fn(&Satir) -> bool| -> Vec<String> {
            rows.iter().filter(|r| self.secim.contains(&r.id) && r.engel().is_none() && f(r)).map(|r| r.id.clone()).collect()
        };
        let kurulacak = kayit.as_ref().map(|k| secilen(&|r| r.kurulabilir(k))).unwrap_or_default();
        let silinecek = secilen(&|r| r.kurulu.is_some());
        let mut kur = false;
        ui.horizontal_wrapped(|ui| {
            let metin = RichText::new(tr!("⬇ Kur / güncelle")).strong();
            kur = ui.add_enabled(!calisiyor && !kurulacak.is_empty(), egui::Button::new(metin)).clicked();
            let metin = RichText::new(tr!("🗑 Kaldır")).color(Color32::from_rgb(180, 30, 30));
            if ui.add_enabled(!calisiyor && !silinecek.is_empty(), egui::Button::new(metin)).clicked() {
                self.onay = Some(Onay::Bilgisayar);
            }
            ui.weak(tr!("{n} bilgisayar seçili", n = self.secim.len()));
        });
        if kur {
            self.gonder(ctx, sh, &id, &e.ad, kurulacak, true);
        }
        if self.onay == Some(Onay::Bilgisayar) {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    Color32::from_rgb(180, 30, 30),
                    tr!("{eklenti} seçilen {n} bilgisayardan kaldırılsın mı? Ayarları da silinir.", eklenti = e.ad, n = silinecek.len()),
                );
                if ui.add_enabled(!silinecek.is_empty(), egui::Button::new(tr!("Evet, kaldır"))).clicked() {
                    self.onay = None;
                    self.gonder(ctx, sh, &id, &e.ad, silinecek.clone(), false);
                }
                if ui.button(tr!("Vazgeç")).clicked() {
                    self.onay = None;
                }
            });
        }
        self.mesaj_ui(ui);
    }
}
