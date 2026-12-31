//! Ayarlar penceresinin "🖥 Bilgisayarlar" sekmesi: bilgisayarların adı, grubu ve genel ayarlardan farkları
//! (kilitli / kilitsiz açılma, ders sonu kilidi, zil, kapanma...) ve kurulu eklentilerinin çalışıp çalışmayacağı. Otomatik oturum ayrı pencerede ayarlanır
//! ([`crate::win_otomatik`]): hesabın şifresi ayar dosyasına yazılmaz, bilgisayarın servisine şifreli gider.
//!
//! Değişiklikler "Kaydet"e kadar taslaktır; yalnızca değiştirilen alanlar yazılır.

use std::collections::{BTreeMap, BTreeSet};

use eframe::egui::{self, Color32, RichText};
use kilitx_common::models::{BilgisayarAyari, IdleAction, Settings, YerelEklenti};
use kilitx_common::tr;
use kilitx_common::zil::{ders_melodisi_yaz, Zil};

use crate::state::{lock, Shared, SharedRef};
use crate::widgets::section;
use crate::ziller;

#[derive(Clone, Default, PartialEq)]
struct Satir {
    ad: String,
    grup: String,
    ayar: BilgisayarAyari,
}

/// Bilgisayarın düzenlenmeyen, canlı bilgileri
struct Canli {
    online: bool,
    /// Otomatik oturum hesabı
    hesap: Option<String>,
    /// Eklenti klasöründeki uygulamalar (bilgisayar kapalıysa son bilinen)
    eklentiler: Vec<YerelEklenti>,
}

#[derive(Default)]
pub struct BilgisayarForm {
    /// İstemci kimliği -> düzenlenen değerler
    taslak: BTreeMap<String, Satir>,
    /// Son yüklenen / kaydedilen değerler
    ilk: BTreeMap<String, Satir>,
    secili: BTreeSet<String>,
    ara: String,
    /// Otomatik Giriş penceresi bu bilgisayarlar için açılsın
    pub auto_login_request: Option<Vec<String>>,
}

/// Ayarın `BilgisayarAyari` içindeki yeri
type Alan = fn(&mut BilgisayarAyari) -> &mut Option<bool>;

/// [`alanlar`] içinde "Kendiliğinden kapansın" satırının sırası
const KAPANMA: usize = 4;

/// Açılışta kilitleme ve ziller ([`BilgisayarForm::ziller_ui`]) dışındaki, bilgisayara özel verilebilen ayarlar:
/// etiket, alan ve genel ayardaki değeri.
fn alanlar(s: &Settings) -> Vec<(&'static str, Alan, bool)> {
    let kapanma = s.shutdown_after_last_lesson || s.idle_action == IdleAction::Shutdown || s.shutdown_times.iter().any(|t| t.enabled);
    vec![
        (tr!("Ders bitiminde kilitlensin"), |a| &mut a.lock_at_lesson_end, s.lock_at_lesson_end),
        (tr!("USB anahtar çıkarılınca kilitlensin"), |a| &mut a.lock_on_usb_removal, s.lock_on_usb_removal),
        (tr!("Kilitliyken Görev Yöneticisi engellensin"), |a| &mut a.disable_task_manager, s.disable_task_manager),
        (tr!("Kilitlenince ses durdurulsun"), |a| &mut a.stop_sound_on_lock, s.stop_sound_on_lock),
        (tr!("Kendiliğinden kapansın"), |a| &mut a.auto_shutdown, kapanma),
        (tr!("Ders sayacı gösterilsin"), |a| &mut a.show_lesson_timer, s.show_lesson_timer),
        (tr!("Kilit ekranında resim / video gösterilsin"), |a| &mut a.show_media, s.show_media),
    ]
}

/// Zilin çalıp çalmayacağı ayarın yeri
fn zil_alani(z: Zil) -> Alan {
    match z {
        Zil::OgrenciGiris => |a| &mut a.bell_at_student_entry,
        Zil::OgretmenGiris => |a| &mut a.bell_at_lesson_start,
        Zil::DersBitis => |a| &mut a.bell_at_lesson_end,
    }
}

fn zil_metni(v: bool) -> &'static str {
    if v {
        tr!("Çalsın")
    } else {
        tr!("Çalmasın")
    }
}

fn acilis_metni(kilitli: bool) -> &'static str {
    if kilitli {
        tr!("🔒 Kilitli")
    } else {
        tr!("🔓 Kilitsiz")
    }
}

fn evet_hayir(v: bool) -> &'static str {
    if v {
        tr!("Evet")
    } else {
        tr!("Hayır")
    }
}

fn uyandirma_ipucu() -> &'static str {
    tr!(
        "Yönetim paneli açıldığında bu bilgisayar kapalıysa Wake on LAN / WLAN ile açılır. Bilgisayarın BIOS \
         ayarlarında da uyandırma açık olmalıdır."
    )
}

fn eklenti_ayarla(a: &mut BilgisayarAyari, kimlik: &str, calissin: bool) {
    if calissin {
        a.kapali_eklentiler.remove(kimlik);
    } else {
        a.kapali_eklentiler.insert(kimlik.to_string());
    }
}

/// Seçilenlerin ortak değeri; farklıysa `None`.
fn ortak<T: PartialEq>(mut it: impl Iterator<Item = T>) -> Option<T> {
    let ilk = it.next()?;
    it.all(|v| v == ilk).then_some(ilk)
}

/// "Genel ayar / evet / hayır" seçimi. `deger` `None`: seçilenlerde farklı. Dönen: yeni seçim.
fn uclu_secim(
    ui: &mut egui::Ui,
    salt: impl std::hash::Hash,
    deger: Option<Option<bool>>,
    genel: bool,
    metin: fn(bool) -> &'static str,
    evet_var: bool,
) -> Option<Option<bool>> {
    let genel_metin = tr!("Genel ayar ({deger})", deger = metin(genel));
    let secili = match deger {
        None => tr!("(farklı)").to_string(),
        Some(None) => genel_metin.clone(),
        Some(Some(v)) => metin(v).to_string(),
    };
    let mut yeni = None;
    egui::ComboBox::from_id_salt(salt).width(170.0).selected_text(secili).show_ui(ui, |ui| {
        let mut sec = |ui: &mut egui::Ui, v: Option<bool>, t: &str| {
            if ui.selectable_label(deger == Some(v), t).clicked() {
                yeni = Some(v);
            }
        };
        sec(ui, None, &genel_metin);
        if evet_var {
            sec(ui, Some(true), metin(true));
        }
        sec(ui, Some(false), metin(false));
    });
    yeni
}

fn satirlar(s: &Shared) -> BTreeMap<String, Satir> {
    s.clients
        .values()
        .map(|c| {
            let ayar = s.data.client_settings.get(&c.id).cloned().unwrap_or_default();
            (c.id.clone(), Satir { ad: c.hostname.clone(), grup: c.group.clone(), ayar })
        })
        .collect()
}

impl BilgisayarForm {
    pub fn load(s: &Shared) -> Self {
        let ilk = satirlar(s);
        BilgisayarForm { taslak: ilk.clone(), ilk, ..Default::default() }
    }

    /// Geliştirme önizlemesi için örnek seçim ve ayar.
    pub fn preview(&mut self) {
        self.secili.insert("ornek-0".into());
        if let Some(r) = self.taslak.get_mut("ornek-0") {
            r.ayar.lock_on_start = Some(false);
            r.ayar.auto_shutdown = Some(false);
            r.ayar.auto_wake = true;
        }
    }

    /// Pencere açıkken bağlanan ya da silinen bilgisayarları, düzenlenmemiş satırların başka yerden
    /// (telefon, ana ekran) değişen değerlerini alır.
    fn sync(&mut self, simdi: BTreeMap<String, Satir>) {
        self.taslak.retain(|id, _| simdi.contains_key(id));
        self.secili.retain(|id| simdi.contains_key(id));
        for (id, yeni) in &simdi {
            match (self.taslak.get_mut(id), self.ilk.get(id)) {
                (Some(t), Some(i)) if yeni != i => {
                    if t.ad == i.ad {
                        t.ad = yeni.ad.clone();
                    }
                    if t.grup == i.grup {
                        t.grup = yeni.grup.clone();
                    }
                    if t.ayar == i.ayar {
                        t.ayar = yeni.ayar.clone();
                    }
                }
                (Some(_), _) => {}
                (None, _) => {
                    self.taslak.insert(id.clone(), yeni.clone());
                }
            }
        }
        self.ilk = simdi;
    }

    /// Değişen satırları panelin verisine yazar. Ayarları bilgisayarlara çağıran gönderir (`push_bundles`).
    pub fn save(&mut self, s: &mut Shared) {
        self.sync(satirlar(s));
        // Genel ayarlardan silinen melodi dosyaları bilgisayarlarda da seçili kalmaz.
        for t in self.taslak.values_mut() {
            t.ayar.eski_melodileri_sil(&s.data.settings);
        }
        for (id, t) in &self.taslak {
            let Some(i) = self.ilk.get(id).filter(|i| *i != t) else { continue };
            if t.ayar != i.ayar {
                s.set_client_settings(id, t.ayar.clone());
            }
            if t.grup != i.grup {
                s.set_group(id, &t.grup);
            }
            if t.ad.trim() != i.ad {
                s.set_name(id, &t.ad);
            }
        }
        *self = BilgisayarForm { secili: std::mem::take(&mut self.secili), ara: std::mem::take(&mut self.ara), ..Self::load(s) };
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, sh: &SharedRef, genel: &Settings) {
        let (canli, gruplar, dersler) = {
            let s = lock(sh);
            self.sync(satirlar(&s));
            let canli: BTreeMap<String, Canli> = s
                .clients
                .values()
                .map(|c| {
                    let eklentiler = c.ext.info.yerel_eklentiler.clone();
                    let eklentiler = eklentiler.or_else(|| s.data.known.get(&c.id).map(|k| k.yerel_eklentiler.clone())).unwrap_or_default();
                    let hesap = c.ext.info.otomatik_giris.as_ref().map(|d| d.hesap.clone());
                    (c.id.clone(), Canli { online: c.online, hesap, eklentiler })
                })
                .collect();
            (canli, s.all_groups(), ziller::ders_sayisi(&s))
        };
        if self.taslak.is_empty() {
            ui.weak(tr!("Henüz bilgisayar yok. Öğrenci bilgisayarları bağlanınca burada listelenir."));
            return;
        }
        let ara = self.ara.trim().to_lowercase();
        let mut gorunen: Vec<String> = self
            .taslak
            .iter()
            .filter(|(id, r)| {
                ara.is_empty() || self.secili.contains(*id) || r.ad.to_lowercase().contains(&ara) || r.grup.to_lowercase().contains(&ara)
            })
            .map(|(id, _)| id.clone())
            .collect();
        // Sıra kayıtlı ada göredir: ad yazılırken satır yer değiştirmesin.
        gorunen.sort_by_key(|id| (self.ilk.get(id).map(|r| r.ad.to_lowercase()), id.clone()));

        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.ara).hint_text(tr!("🔍 Ad ya da grup ara")).desired_width(220.0));
            if ui.button(tr!("Tümünü Seç")).clicked() {
                self.secili.extend(gorunen.iter().cloned());
            }
            if ui.button(tr!("Seçimi Kaldır")).clicked() {
                self.secili.clear();
            }
        });
        ui.add_space(4.0);
        let ozel_alanlar = alanlar(genel);
        egui::ScrollArea::vertical().id_salt("bilgisayar-listesi").max_height(190.0).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("bilgisayar-tablosu").striped(true).num_columns(7).spacing([14.0, 6.0]).show(ui, |ui| {
                ui.label("");
                ui.strong(tr!("Bilgisayar"));
                ui.strong(tr!("Grup"));
                ui.strong(tr!("Açılışta"));
                ui.strong(tr!("Otomatik oturum"));
                ui.strong(tr!("Otomatik uyandır")).on_hover_text(uyandirma_ipucu());
                ui.strong(tr!("Özel ayar"));
                ui.end_row();
                for id in &gorunen {
                    let (Some(r), Some(Canli { online, hesap, .. })) = (self.taslak.get_mut(id), canli.get(id)) else { continue };
                    let mut sec = self.secili.contains(id);
                    if ui.checkbox(&mut sec, "").changed() {
                        if sec {
                            self.secili.insert(id.clone());
                        } else {
                            self.secili.remove(id);
                        }
                    }
                    let ad = RichText::new(&r.ad);
                    ui.label(if *online { ad } else { ad.weak() }).on_hover_text(if *online { tr!("çevrimiçi") } else { tr!("çevrimdışı") });
                    ui.label(if r.grup.is_empty() { "-" } else { &r.grup });
                    if let Some(v) = uclu_secim(ui, ("acilis", id), Some(r.ayar.lock_on_start), genel.lock_on_start, acilis_metni, true) {
                        r.ayar.lock_on_start = v;
                    }
                    let metin = match hesap {
                        Some(h) if !h.is_empty() => format!("🔑 {h}"),
                        Some(_) => tr!("kapalı").to_string(),
                        None => "-".to_string(),
                    };
                    if ui.add_enabled(*online, egui::Button::new(metin).small()).on_hover_text(tr!("Otomatik oturum açılacak hesabı ayarla")).clicked() {
                        self.auto_login_request = Some(vec![id.clone()]);
                    }
                    ui.checkbox(&mut r.ayar.auto_wake, "").on_hover_text(uyandirma_ipucu());
                    let n = ozel_alanlar.iter().filter(|(_, alan, _)| alan(&mut r.ayar).is_some()).count()
                        + r.ayar.ozel_zil_sayisi()
                        + r.ayar.kapali_eklentiler.len();
                    if n == 0 {
                        ui.weak("-");
                    } else {
                        ui.label(n.to_string());
                    }
                    ui.end_row();
                }
            });
        });
        ui.add_space(6.0);

        let ids: Vec<String> = self.secili.iter().cloned().collect();
        if ids.is_empty() {
            ui.weak(tr!("Ad, grup ve diğer ayarlar için listeden bir ya da birkaç bilgisayar seçin."));
        } else {
            section(ui, &tr!("Seçili {n} bilgisayarın ayarları", n = ids.len()), |ui| self.secili_ui(ui, &ids, genel, &gruplar, &canli, dersler));
        }
        ui.weak(tr!(
            "\"Genel ayar\" seçiliyken ⚙ Genel sekmesindeki değer geçerlidir. Kapalı bilgisayara ayar, açılıp panele \
             bağlanınca ulaşır; kilitli / kilitsiz açılma bir sonraki açılıştan itibaren uygulanır."
        ));
    }

    fn secili_ui(
        &mut self,
        ui: &mut egui::Ui,
        ids: &[String],
        genel: &Settings,
        gruplar: &[String],
        canli: &BTreeMap<String, Canli>,
        dersler: usize,
    ) {
        // İki sütun hâlinde: etiket + seçim, etiket + seçim
        let mut hucre = 0;
        let mut bitir = move |ui: &mut egui::Ui| {
            hucre += 1;
            if hucre % 2 == 0 {
                ui.end_row();
            }
        };
        egui::Grid::new("bilgisayar-ayarlari").num_columns(4).spacing([14.0, 6.0]).show(ui, |ui| {
            if let [id] = ids {
                if let Some(r) = self.taslak.get_mut(id) {
                    ui.label(tr!("Bilgisayar adı"));
                    ui.add(egui::TextEdit::singleline(&mut r.ad).char_limit(60).desired_width(160.0))
                        .on_hover_text(tr!("Boş bırakılırsa bilgisayarın kendi adı kullanılır."));
                    bitir(ui);
                }
            }
            ui.label(tr!("Grup"));
            let grup = ortak(ids.iter().filter_map(|id| self.taslak.get(id)).map(|r| r.grup.clone()));
            let secili = match &grup {
                None => tr!("(farklı)"),
                Some(g) if g.is_empty() => tr!("(grupsuz)"),
                Some(g) => g,
            };
            let mut yeni_grup = None;
            egui::ComboBox::from_id_salt("bilgisayar-grubu").width(170.0).selected_text(secili).show_ui(ui, |ui| {
                if ui.selectable_label(grup.as_deref() == Some(""), tr!("(grupsuz)")).clicked() {
                    yeni_grup = Some(String::new());
                }
                for g in gruplar {
                    if ui.selectable_label(grup.as_ref() == Some(g), g).clicked() {
                        yeni_grup = Some(g.clone());
                    }
                }
            });
            if let Some(g) = yeni_grup {
                self.her_biri(ids, |r| r.grup = g.clone());
            }
            bitir(ui);

            ui.label(tr!("Bilgisayar açılınca"));
            self.ayar_secimi(ui, ids, "acilis-secili", |a| &mut a.lock_on_start, genel.lock_on_start, acilis_metni, true);
            bitir(ui);

            ui.label(tr!("Otomatik oturum"));
            let online: Vec<String> = ids.iter().filter(|id| canli.get(*id).is_some_and(|c| c.online)).cloned().collect();
            if ui
                .add_enabled(!online.is_empty(), egui::Button::new(tr!("🔑 Hesabı ayarla…")))
                .on_disabled_hover_text(tr!("Bilgisayar açık olmalı."))
                .clicked()
            {
                self.auto_login_request = Some(online);
            }
            bitir(ui);

            ui.label(tr!("Kapalıyken otomatik uyandırılsın mı?")).on_hover_text(uyandirma_ipucu());
            let deger = self.ortak_ayar(ids, |a| a.auto_wake);
            let mut yeni = None;
            egui::ComboBox::from_id_salt("otomatik-uyandir").width(170.0).selected_text(deger.map_or(tr!("(farklı)"), evet_hayir)).show_ui(
                ui,
                |ui| {
                    for v in [true, false] {
                        if ui.selectable_label(deger == Some(v), evet_hayir(v)).clicked() {
                            yeni = Some(v);
                        }
                    }
                },
            );
            if let Some(v) = yeni {
                self.her_biri(ids, |r| r.ayar.auto_wake = v);
            }
            bitir(ui);

            for (i, (etiket, alan, genel_deger)) in alanlar(genel).into_iter().enumerate() {
                ui.label(etiket);
                // Kapanma saatleri genel ayardadır: tek bilgisayarda yalnızca kapatılabilir.
                let evet_var = i != KAPANMA;
                self.ayar_secimi(ui, ids, ("ayar", i), alan, genel_deger, evet_hayir, evet_var);
                bitir(ui);
            }
        });
        let acik = ids.iter().any(|id| {
            self.taslak.get(id).is_some_and(|r| !r.ayar.lock_on_start.unwrap_or(genel.lock_on_start))
                && canli.get(id).and_then(|c| c.hesap.as_ref()).is_some_and(|h| !h.is_empty())
        });
        if acik {
            ui.colored_label(
                Color32::from_rgb(170, 110, 0),
                tr!("⚠ Hem otomatik oturum açan hem kilitsiz açılan bilgisayarı, açan herkes şifresiz kullanabilir."),
            );
        }
        ui.add_space(6.0);
        self.ziller_ui(ui, ids, genel, dersler);
        ui.add_space(6.0);
        if ui.button(tr!("↺ Seçilenlerde genel ayarlara dön")).clicked() {
            // Eklentilerin ve otomatik uyandırmanın genel ayarı yoktur: oldukları gibi kalır.
            self.her_biri(ids, |r| {
                r.ayar = BilgisayarAyari {
                    kapali_eklentiler: std::mem::take(&mut r.ayar.kapali_eklentiler),
                    auto_wake: r.ayar.auto_wake,
                    ..Default::default()
                }
            });
        }
        ui.add_space(6.0);
        self.eklentiler_ui(ui, ids, canli);
    }

    /// Seçilenlerin ayarının ortak değeri; farklıysa `None`.
    fn ortak_ayar<T: PartialEq>(&self, ids: &[String], f: impl Fn(&BilgisayarAyari) -> T) -> Option<T> {
        ortak(ids.iter().filter_map(|id| self.taslak.get(id)).map(|r| f(&r.ayar)))
    }

    /// Seçili bilgisayarların zilleri: çalıp çalmayacağı, melodisi, dakikası ve her derse ayrı melodi. Seçilmeyen
    /// her değerde genel zil geçerlidir.
    fn ziller_ui(&mut self, ui: &mut egui::Ui, ids: &[String], genel: &Settings, dersler: usize) {
        ui.strong(tr!("🔔 Ders zilleri"));
        egui::Grid::new("bilgisayar-zilleri").num_columns(4).spacing([14.0, 6.0]).show(ui, |ui| {
            for z in Zil::HEPSI {
                ui.label(z.ad());
                self.ayar_secimi(ui, ids, ("zil", z.kimlik()), zil_alani(z), genel.bell_enabled(z), zil_metni, true);
                let deger = self.ortak_ayar(ids, |a| a.melody(z).map(str::to_string));
                let bos = tr!("Genel ayar ({deger})", deger = ziller::melody_name(genel, genel.melody(z)));
                let secili = deger.as_ref().map(|v| v.as_deref());
                if let Some(v) = ziller::melodi_kutusu(ui, ("bilgisayar-melodi", z.kimlik()), genel, secili, Some(&bos), 230.0) {
                    self.her_biri(ids, |r| *r.ayar.melody_mut(z) = v.clone());
                }
                ziller::dinle_dugmesi(ui, genel, secili.flatten().unwrap_or(genel.melody(z)), tr!("▶ Dinle"));
                ui.end_row();
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr!("Öğrenci giriş zili dersten kaç dakika önce çalsın:"));
            let deger = self.ortak_ayar(ids, |a| a.student_entry_minutes);
            let mut genelde = deger == Some(None);
            let mut n = deger.flatten().unwrap_or(genel.student_entry_minutes);
            if ui.checkbox(&mut genelde, tr!("Genel ayar ({deger})", deger = genel.student_entry_minutes)).changed() {
                self.her_biri(ids, |r| r.ayar.student_entry_minutes = (!genelde).then_some(n));
            }
            if !genelde && ui.add(egui::DragValue::new(&mut n).range(1..=60)).changed() {
                self.her_biri(ids, |r| r.ayar.student_entry_minutes = Some(n));
            }
            if deger.is_none() {
                ui.weak(tr!("(farklı)"));
            }
        });
        // Derse özel melodi seçilmeyince bu bilgisayarlarda çalacak olan
        let taban = self.ortak_ayar(ids, |a| BilgisayarAyari { lesson_melodies: Vec::new(), ..a.clone() }.apply(genel));
        let secim = |i, z| self.ortak_ayar(ids, |a| ziller::ders_melodisi(&a.lesson_melodies, i, z).to_string());
        if let Some((i, z, m)) = ziller::ders_tablosu(ui, "bilgisayar-ders-zilleri", genel, dersler, taban.as_ref(), secim) {
            self.her_biri(ids, |r| ders_melodisi_yaz(&mut r.ayar.lesson_melodies, i, z, &m));
        }
        ui.weak(tr!("Özel zil seçilmeyen her yerde genel zil çalar."));
    }

    /// Seçili bilgisayarlarda kurulu eklentiler: çalışsın / çalışmasın.
    fn eklentiler_ui(&mut self, ui: &mut egui::Ui, ids: &[String], canli: &BTreeMap<String, Canli>) {
        ui.strong(tr!("🧩 Eklentiler"));
        // Eklenti -> kurulu olduğu seçili bilgisayarlar
        let mut kurulu: BTreeMap<&str, (&YerelEklenti, Vec<String>)> = BTreeMap::new();
        for id in ids {
            for e in canli.get(id).into_iter().flat_map(|c| &c.eklentiler) {
                kurulu.entry(&e.id).or_insert_with(|| (e, Vec::new())).1.push(id.clone());
            }
        }
        if kurulu.is_empty() {
            ui.weak(tr!("Seçili bilgisayarlarda eklenti yok. Eklentiler ana ekrandaki 🧩 Eklentiler penceresinden kurulur."));
            return;
        }
        let metin = |calissin: bool| if calissin { tr!("Çalışsın") } else { tr!("Çalışmasın") };
        egui::Grid::new("bilgisayar-eklentileri").num_columns(3).spacing([14.0, 6.0]).show(ui, |ui| {
            for (kimlik, (e, sahip)) in kurulu {
                ui.label(format!("{} {}", e.ad, e.surum).trim()).on_hover_text(if e.aciklama.is_empty() { kimlik } else { &e.aciklama });
                let deger = ortak(sahip.iter().filter_map(|id| self.taslak.get(id)).map(|r| !r.ayar.kapali_eklentiler.contains(kimlik)));
                let mut yeni = None;
                egui::ComboBox::from_id_salt(("eklenti", kimlik)).width(170.0).selected_text(deger.map_or(tr!("(farklı)"), metin)).show_ui(ui, |ui| {
                    for v in [true, false] {
                        if ui.selectable_label(deger == Some(v), metin(v)).clicked() {
                            yeni = Some(v);
                        }
                    }
                });
                if let Some(v) = yeni {
                    self.her_biri(&sahip, |r| eklenti_ayarla(&mut r.ayar, kimlik, v));
                }
                ui.horizontal(|ui| {
                    if e.zil {
                        ui.weak(tr!("🔔 Zil çalınca çalışır"));
                    }
                    if ids.len() > 1 {
                        ui.weak(tr!("{n} bilgisayarda", n = sahip.len()));
                    }
                });
                ui.end_row();
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn ayar_secimi(
        &mut self,
        ui: &mut egui::Ui,
        ids: &[String],
        salt: impl std::hash::Hash,
        alan: Alan,
        genel: bool,
        metin: fn(bool) -> &'static str,
        evet_var: bool,
    ) {
        let deger = ortak(ids.iter().filter_map(|id| self.taslak.get(id)).map(|r| *alan(&mut r.ayar.clone())));
        if let Some(v) = uclu_secim(ui, salt, deger, genel, metin, evet_var) {
            self.her_biri(ids, |r| *alan(&mut r.ayar) = v);
        }
    }

    fn her_biri(&mut self, ids: &[String], f: impl Fn(&mut Satir)) {
        for id in ids {
            if let Some(r) = self.taslak.get_mut(id) {
                f(r);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_saves_only_changes() {
        let dir = std::env::temp_dir().join(format!("kilitx-bilgisayar-sekmesi-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sh = Shared::for_test(dir.join("yonetim.json"));
        let mut s = lock(&sh);
        for (id, ad) in [("a", "Tahta A"), ("b", "Tahta B")] {
            s.data.known.insert(id.into(), crate::state::KnownClient { hostname: ad.into(), ..Default::default() });
        }
        s.save();
        let sh2 = Shared::for_test(s.data_path().clone());
        drop(s);
        let mut s = lock(&sh2);
        let mut f = BilgisayarForm::load(&s);
        f.her_biri(&["a".into(), "b".into()], |r| r.ayar.lock_on_start = Some(false));
        f.taslak.get_mut("a").unwrap().ad = "Laboratuvar 1".into();
        // Pencere açıkken başka yerden yapılan değişiklik kaydedince geri alınmaz.
        s.set_group("b", "10-A");
        f.save(&mut s);
        assert!(!s.bundle_for("", "a").settings.lock_on_start);
        assert!(!s.bundle_for("", "b").settings.lock_on_start);
        assert_eq!(s.clients["a"].hostname, "Laboratuvar 1");
        assert_eq!(s.clients["b"].group, "10-A");
        assert!(!s.data.client_names.contains_key("b"));
        f.her_biri(&["a".into()], |r| r.ayar = BilgisayarAyari::default());
        f.save(&mut s);
        assert_eq!(s.data.client_settings.keys().collect::<Vec<_>>(), ["b"]);
        // Bilgisayara özel zil yalnızca o bilgisayarda çalar; seçim kaldırılınca kayıt kalmaz.
        f.her_biri(&["a".into()], |r| ders_melodisi_yaz(&mut r.ayar.lesson_melodies, 2, Zil::DersBitis, "elise"));
        f.save(&mut s);
        assert_eq!(s.bundle_for("", "a").settings.lesson_melody(Zil::DersBitis, Some(2)), "elise");
        assert_eq!(s.bundle_for("", "a").settings.lesson_melody(Zil::DersBitis, Some(1)), "");
        assert_eq!(s.bundle_for("", "b").settings.lesson_melody(Zil::DersBitis, Some(2)), "");
        f.her_biri(&["a".into()], |r| ders_melodisi_yaz(&mut r.ayar.lesson_melodies, 2, Zil::DersBitis, ""));
        f.save(&mut s);
        assert!(!s.data.client_settings.contains_key("a"));
        // Kapatılan eklenti bilgisayara giden ayarda bulunur; açılınca kayıt kalmaz.
        f.her_biri(&["a".into()], |r| eklenti_ayarla(&mut r.ayar, "akac", false));
        f.save(&mut s);
        assert!(s.bundle_for("", "a").ozel.kapali_eklentiler.contains("akac"));
        f.her_biri(&["a".into()], |r| eklenti_ayarla(&mut r.ayar, "akac", true));
        f.save(&mut s);
        assert!(!s.data.client_settings.contains_key("a"));
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shutdown_row() {
        let mut a = BilgisayarAyari::default();
        *(alanlar(&Settings::default())[KAPANMA].1)(&mut a) = Some(false);
        assert_eq!(a.auto_shutdown, Some(false));
    }

    #[test]
    fn mixed_values() {
        assert_eq!(ortak([Some(true), Some(true)].into_iter()), Some(Some(true)));
        assert_eq!(ortak([Some(true), None].into_iter()), None);
    }
}
