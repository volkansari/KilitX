use std::path::PathBuf;

use chrono::Local;
use eframe::egui::{self, Align, Color32, Layout, RichText};
use kilitx_common::crypto::{random_token, sha256_hex};
use kilitx_common::models::{KeyEntry, KeyKind};
use kilitx_common::totp;
use kilitx_common::tr;
use kilitx_common::util::human_size;
use kilitx_common::{OLD_USB_KEY_FILE, USB_KEY_FILE};

use crate::state::{lock, SharedRef};
use crate::widgets::{dialog, status_line, tab_bar};

/// KilitX servisinin kimliği değişen bilgisayarlar: mobil kod anahtarları, yönetici onaylayana
/// kadar bunlara gönderilmez (bilgisayar yeniden kurulduysa kimliğin değişmesi normaldir).
fn key_conflicts(ui: &mut egui::Ui, sh: &SharedRef) {
    let list: Vec<(String, String)> = {
        let s = lock(sh);
        s.key_conflicts
            .keys()
            .map(|id| (id.clone(), s.clients.get(id).map(|c| c.hostname.clone()).unwrap_or_else(|| id.clone())))
            .collect()
    };
    if list.is_empty() {
        return;
    }
    ui.separator();
    ui.colored_label(Color32::from_rgb(190, 110, 0), RichText::new(tr!("⚠ Çevrimdışı mobil kod: kimliği değişen bilgisayarlar")).strong());
    ui.weak(tr!(
        "Bu bilgisayarların KilitX servisi farklı bir kimlikle bağlandı; mobil kod anahtarları gönderilmedi. \
         Bilgisayar yeniden kurulduysa onaylayın. Beklemediğiniz bir değişiklikse onaylamayın."
    ));
    for (id, name) in list {
        ui.horizontal(|ui| {
            ui.label(&name);
            if ui.button(tr!("Onayla")).clicked() {
                let mut s = lock(sh);
                if let Some(key) = s.key_conflicts.remove(&id) {
                    s.data.service_keys.insert(id.clone(), key);
                    s.save();
                    s.log(tr!("🔑 {ad}: yeni servis kimliği onaylandı", ad = name));
                    // İstemci bir sonraki pakette anahtarları yeniden ister.
                    if let Some(c) = s.clients.get(&id) {
                        let bundle = s.bundle_for(&c.group, &c.id);
                        s.send_to(std::iter::once(&id), kilitx_common::protocol::ToClient::Bundle(bundle));
                    }
                }
            }
            if ui.button(tr!("Yoksay")).clicked() {
                lock(sh).key_conflicts.remove(&id);
            }
        });
    }
}

struct DiskRow {
    mount: PathBuf,
    name: String,
    fs: String,
    total: u64,
    removable: bool,
}

#[derive(Default)]
pub struct KeysWin {
    pub open: bool,
    tab: usize,
    teacher: String,
    disks: Vec<DiskRow>,
    show_all: bool,
    sel_disk: Option<PathBuf>,
    /// Oluşturulacak mobil anahtar yönetici anahtarı mı
    admin: bool,
    /// Son oluşturulan mobil anahtar (öğretmen, anahtar, no, yönetici mi)
    new_mobile: Option<(String, String, u64, bool)>,
    /// Listede anahtarı gösterilen mobil anahtarın kimliği
    reveal: Option<u64>,
    /// Açık QR penceresi: (öğretmen, QR görüntüsü, PNG, bağlantı)
    qr: Option<(String, egui::TextureHandle, Vec<u8>, String)>,
    text: crate::win_metin::TextBox,
    msg: Option<(bool, String)>,
    /// ZIP'e yönetici anahtarlarının QR kodları da eklensin mi
    zip_admins: bool,
    /// Toplu ekleme: okunan adlar (ad, seçili mi)
    bulk: Vec<(String, bool)>,
    /// Toplu ekleme: elle yapıştırılan ad listesi
    bulk_text: String,
    /// Toplu ekleme: anahtarı zaten olan adlar için de yeni anahtar oluşturulsun
    bulk_dups: bool,
    /// Son toplu eklemede oluşturulan anahtarlar
    bulk_created: Vec<u64>,
}

/// Mobil anahtar: (öğretmen, gizli anahtar, no, yönetici mi)
type MobileRow = (String, String, u64, bool);

fn mobile_keys(sh: &SharedRef) -> Vec<MobileRow> {
    lock(sh)
        .data
        .keys
        .iter()
        .filter_map(|k| match &k.kind {
            KeyKind::Mobile { secret } => Some((k.teacher.clone(), secret.clone(), k.id, k.admin)),
            _ => None,
        })
        .collect()
}

fn key_link(sh: &SharedRef, teacher: &str, secret: &str, id: u64, admin: bool) -> String {
    let s = lock(sh);
    totp::key_uri(teacher, secret, s.data.bulut.cloud_ref(id, admin))
}

/// Anahtarların QR kod resimlerini (altında öğretmen adı) tek ZIP olarak kaydeder.
fn save_qr_zip(sh: &SharedRef, keys: &[MobileRow], default_name: &str) -> Option<(bool, String)> {
    if keys.is_empty() {
        return Some((false, tr!("ZIP'e eklenecek mobil anahtar yok.").into()));
    }
    let path = rfd::FileDialog::new()
        .set_title(tr!("QR kodlarını kaydet"))
        .set_file_name(default_name)
        .add_filter(tr!("ZIP dosyası"), &["zip"])
        .save_file()?;
    let names = crate::qr_resim::file_names(&keys.iter().map(|k| k.0.clone()).collect::<Vec<_>>(), "png");
    let mut files = Vec::new();
    for ((teacher, secret, id, admin), name) in keys.iter().zip(names) {
        let uri = key_link(sh, teacher, secret, *id, *admin);
        let Some(png) = crate::qr_resim::card(&uri, teacher).and_then(|img| crate::qr_resim::png_bytes(&img)) else {
            return Some((false, tr!("{ogretmen} için QR kod oluşturulamadı.", ogretmen = teacher)));
        };
        files.push((name, png));
    }
    let n = files.len();
    Some(match std::fs::write(&path, crate::qr_resim::zip(&files)) {
        Ok(()) => {
            lock(sh).log(tr!("🔳 {n} mobil anahtarın QR kodu ZIP olarak kaydedildi", n = n));
            (true, tr!("{n} QR kod kaydedildi: {dosya}", n = n, dosya = path.display()))
        }
        Err(e) => (false, tr!("ZIP kaydedilemedi: {hata}", hata = e)),
    })
}

/// Anahtarları Excel dosyası olarak kaydeder: "Öğretmen Adı Soyadı" ve "Anahtar" sütunları.
fn save_keys_xlsx(sh: &SharedRef, keys: &[MobileRow]) -> Option<(bool, String)> {
    if keys.is_empty() {
        return Some((false, tr!("Dışa aktarılacak mobil anahtar yok.").into()));
    }
    let path = rfd::FileDialog::new()
        .set_title(tr!("Anahtar listesini kaydet"))
        .set_file_name(format!("KilitX-anahtarlar-{}.xlsx", Local::now().format("%Y-%m-%d")))
        .add_filter(tr!("Excel dosyası"), &["xlsx"])
        .save_file()?;
    let rows: Vec<Vec<String>> = keys.iter().map(|(teacher, secret, _, _)| vec![teacher.clone(), secret.clone()]).collect();
    let bytes = crate::tablo::xlsx_write("Anahtarlar", &["Öğretmen Adı Soyadı", "Anahtar"], &rows, &[34.0, 44.0]);
    let n = rows.len();
    Some(match std::fs::write(&path, bytes) {
        Ok(()) => {
            lock(sh).log(tr!("📊 {n} mobil anahtar Excel dosyasına aktarıldı", n = n));
            (true, tr!("{n} anahtar Excel'e aktarıldı: {dosya}", n = n, dosya = path.display()))
        }
        Err(e) => (false, tr!("Excel dosyası kaydedilemedi: {hata}", hata = e)),
    })
}

fn zip_file_name() -> String {
    format!("KilitX-QR-kodlari-{}.zip", Local::now().format("%Y-%m-%d"))
}

/// Mobil anahtarın QR kodu (bkz. [`totp::key_uri`]), altında öğretmenin adı: ekran görüntüsü ve PNG.
pub(crate) fn qr_texture(ctx: &egui::Context, uri: &str, teacher: &str) -> Option<(egui::TextureHandle, Vec<u8>)> {
    let img = crate::qr_resim::card(uri, teacher)?;
    let png = crate::qr_resim::png_bytes(&img)?;
    let color = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    // Keskin kenarlar için büyütmede en yakın komşu değil, küçültmede yumuşak: yazı da okunur kalsın.
    Some((ctx.load_texture("mobil-anahtar-qr", color, egui::TextureOptions::LINEAR), png))
}

impl KeysWin {
    pub fn open_win(&mut self) {
        self.open = true;
        self.msg = None;
        self.refresh_disks();
    }

    /// Geliştirme önizlemesi (ekran görüntüleri): örnek anahtarlar ve toplu ekleme listesi (bkz. [`crate::preview`]).
    pub fn preview(&mut self, ctx: &egui::Context, sh: &SharedRef, qr: bool) {
        {
            let mut s = lock(sh);
            if s.data.keys.is_empty() {
                for (i, t) in ["Ayşe Yılmaz", "Mehmet Demir", "Ayşe Yılmaz", "Zeynep Kaya"].iter().enumerate() {
                    s.data.keys.push(KeyEntry {
                        id: 100 + i as u64,
                        teacher: t.to_string(),
                        kind: KeyKind::Mobile { secret: totp::generate_secret() },
                        created: Local::now().naive_local(),
                        admin: false,
                    });
                }
            }
        }
        self.open = true;
        if qr {
            self.tab = 3;
            if let Some((t, sec, id, admin)) = mobile_keys(sh).into_iter().next() {
                self.open_qr(ctx, sh, &t, &sec, id, admin);
            }
        } else {
            self.tab = 1;
            let names = ["Ali Can", "Mehmet Demir", "Elif Şahin", "İsmail Öztürk", "Gülşen Çelik", "Ali Can", "Hüseyin Ağaoğlu"];
            self.set_bulk(sh, names.iter().map(|s| s.to_string()).collect());
            self.msg = Some((true, tr!("{n} ad okundu. Listeyi kontrol edip \"Anahtarları Oluştur\"a basın.", n = 7)));
        }
    }

    fn refresh_disks(&mut self) {
        let disks = sysinfo::Disks::new_with_refreshed_list();
        self.disks = disks
            .list()
            .iter()
            .map(|d| DiskRow {
                mount: d.mount_point().to_path_buf(),
                name: d.name().to_string_lossy().to_string(),
                fs: d.file_system().to_string_lossy().to_string(),
                total: d.total_space(),
                removable: d.is_removable(),
            })
            .collect();
        if let Some(sel) = &self.sel_disk {
            if !self.disks.iter().any(|d| &d.mount == sel) {
                self.sel_disk = None;
            }
        }
    }

    pub fn show(&mut self, ctx: &egui::Context, sh: &SharedRef) {
        if !self.open {
            return;
        }
        let mut open = self.open;
        dialog(ctx, tr!("Anahtar Ekle"), &mut open, [620.0, 500.0]).show(ctx, |ui| {
            tab_bar(ui, &mut self.tab, &[tr!("📱 Mobil Anahtar"), tr!("📥 Toplu Ekle (Excel)"), tr!("🔌 USB Anahtar"), tr!("📋 Kayıtlı Anahtarlar")]);
            match self.tab {
                0 => self.mobile_tab(ui, sh),
                1 => self.bulk_tab(ui, sh),
                2 => self.usb_tab(ui, sh),
                _ => self.list_tab(ui, sh),
            }
            key_conflicts(ui, sh);
        });
        self.open = open && self.open;
        if !self.open {
            self.qr = None;
        }
        self.show_qr(ctx);
    }

    /// Anahtarın QR kodunu açar; okul kimliği ve anahtar no da yazılır (telefondan bulut yönetimi için).
    fn open_qr(&mut self, ctx: &egui::Context, sh: &SharedRef, teacher: &str, secret: &str, id: u64, admin: bool) {
        let uri = key_link(sh, teacher, secret, id, admin);
        match qr_texture(ctx, &uri, teacher) {
            Some((tex, png)) => {
                self.text = Default::default();
                self.qr = Some((teacher.to_string(), tex, png, uri));
            }
            None => self.msg = Some((false, tr!("QR kod oluşturulamadı.").into())),
        }
    }

    fn show_qr(&mut self, ctx: &egui::Context) {
        let Some((teacher, tex, png, uri)) = &self.qr else { return };
        let mut open = true;
        let mut saved = None;
        dialog(ctx, tr!("Mobil Anahtar QR Kodu"), &mut open, [380.0, 560.0]).resizable(false).show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                let [w, h] = tex.size();
                ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(300.0, 300.0 * h as f32 / w.max(1) as f32)));
                ui.add_space(6.0);
                if ui.button(tr!("💾 PNG olarak kaydet")).clicked() {
                    let name = crate::qr_resim::file_names(std::slice::from_ref(teacher), "png").remove(0);
                    if let Some(p) = rfd::FileDialog::new().set_title(tr!("QR kodu kaydet")).set_file_name(&name).add_filter(tr!("PNG resmi"), &["png"]).save_file() {
                        saved = Some(match std::fs::write(&p, png) {
                            Ok(()) => (true, tr!("QR kod kaydedildi: {dosya}", dosya = p.display())),
                            Err(e) => (false, tr!("Kaydedilemedi: {hata}", hata = e)),
                        });
                    }
                }
                ui.add_space(6.0);
                ui.label(tr!("Öğretmen, KilitX Mobil uygulamasında \"Anahtar ekle → QR kodu okut\" ile bu kodu okutur ya da kaydedilen resmi \"QR kod resmi yükle\" ile seçer; anahtar telefona kaydedilir."));
                ui.add_space(4.0);
                ui.colored_label(
                    Color32::from_rgb(190, 110, 20),
                    tr!("⚠ QR kod anahtarın kendisidir. Projeksiyonda veya öğrencilerin görebileceği bir ekranda göstermeyin."),
                );
            });
            ui.separator();
            self.text.ui(ui, uri);
        });
        if saved.is_some() {
            self.msg = saved;
        }
        if !open {
            self.qr = None;
            self.text = Default::default();
        }
    }

    fn bulk_tab(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        ui.add_space(4.0);
        ui.label(tr!(
            "Öğretmen adlarını Excel (.xlsx), CSV ya da metin dosyasından okuyun veya aşağıya yapıştırın; seçilen her öğretmen \
             için bir öğretmen mobil anahtarı oluşturulur. Ad sütunu başlıktan bulunur (\"Adı Soyadı\", \"Öğretmen\", ayrı \"Ad\" ve \"Soyad\"); \
             başlık yoksa adların yazdığı sütun alınır."
        ));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.button(tr!("📂 Excel / CSV dosyası seç…")).clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .set_title(tr!("Öğretmen listesi"))
                    .add_filter(tr!("Excel ya da CSV"), &["xlsx", "xlsm", "csv", "txt", "xls"])
                    .pick_file()
                {
                    match crate::tablo::read_rows(&p) {
                        Ok(rows) => {
                            let names = crate::tablo::teacher_names(&rows);
                            self.msg = Some(if names.is_empty() {
                                (false, tr!("Dosyada öğretmen adı bulunamadı.").into())
                            } else {
                                (true, tr!("{n} ad okundu. Listeyi kontrol edip \"Anahtarları Oluştur\"a basın.", n = names.len()))
                            });
                            self.set_bulk(sh, names);
                        }
                        Err(e) => self.msg = Some((false, e)),
                    }
                }
            }
            ui.weak(tr!("ya da her satıra bir ad yazın / Excel'den kopyalayıp yapıştırın:"));
        });
        let resp = ui.add(
            egui::TextEdit::multiline(&mut self.bulk_text)
                .hint_text(tr!("Ayşe Yılmaz\nAli Can\n…"))
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        if resp.changed() {
            let names = crate::tablo::teacher_names(&crate::tablo::csv_rows(&self.bulk_text));
            self.set_bulk(sh, names);
        }
        if !self.bulk.is_empty() {
            let existing: std::collections::HashSet<String> = lock(sh).data.keys.iter().map(|k| k.teacher.trim().to_lowercase()).collect();
            ui.horizontal(|ui| {
                let n = self.bulk.iter().filter(|b| b.1).count();
                ui.label(RichText::new(tr!("{toplam} ad, {n} seçili", toplam = self.bulk.len(), n = n)).strong());
                if ui.small_button(tr!("Tümünü seç")).clicked() {
                    self.bulk.iter_mut().for_each(|b| b.1 = true);
                }
                if ui.small_button(tr!("Hiçbiri")).clicked() {
                    self.bulk.iter_mut().for_each(|b| b.1 = false);
                }
                if ui.checkbox(&mut self.bulk_dups, tr!("Anahtarı olanlara da yeni anahtar oluştur")).changed() {
                    let dups = self.bulk_dups;
                    self.bulk.iter_mut().for_each(|b| b.1 = dups || !existing.contains(&b.0.trim().to_lowercase()));
                }
            });
            egui::ScrollArea::vertical().max_height(170.0).id_salt("bulk_names").show(ui, |ui| {
                egui::Grid::new("bulk_grid").num_columns(2).striped(true).show(ui, |ui| {
                    let mut counts = std::collections::HashMap::new();
                    for (name, _) in &self.bulk {
                        *counts.entry(name.trim().to_lowercase()).or_insert(0) += 1;
                    }
                    for (name, on) in &mut self.bulk {
                        let key = name.trim().to_lowercase();
                        ui.checkbox(on, name.as_str());
                        if existing.contains(&key) {
                            ui.colored_label(Color32::from_rgb(190, 110, 20), tr!("anahtarı var"));
                        } else if counts.get(&key).copied().unwrap_or(0) > 1 {
                            ui.colored_label(Color32::from_rgb(190, 110, 20), tr!("listede birden çok (aynı adlı iki öğretmen değilse birini kaldırın)"));
                        } else {
                            ui.label("");
                        }
                        ui.end_row();
                    }
                });
            });
        }
        status_line(ui, &self.msg);
        ui.separator();
        ui.horizontal(|ui| {
            if !self.bulk_created.is_empty() {
                let ids = self.bulk_created.clone();
                if ui
                    .button(tr!("📦 Oluşturulan {n} anahtarın QR kodlarını ZIP indir", n = ids.len()))
                    .on_hover_text(tr!("Her öğretmenin QR kodu, altında adı yazan ayrı bir resim; dosya adı öğretmenin adı"))
                    .clicked()
                {
                    let keys: Vec<MobileRow> = mobile_keys(sh).into_iter().filter(|k| ids.contains(&k.2)).collect();
                    if let Some(m) = save_qr_zip(sh, &keys, &zip_file_name()) {
                        self.msg = Some(m);
                    }
                }
                if ui
                    .button(tr!("📊 Excel'e aktar"))
                    .on_hover_text(tr!("Oluşturulan anahtarlar .xlsx dosyasına yazılır: öğretmen adı soyadı ve anahtar ayrı sütunlarda.\nDosya anahtarların kendisini içerir; güvenli saklayın."))
                    .clicked()
                {
                    let keys: Vec<MobileRow> = mobile_keys(sh).into_iter().filter(|k| ids.contains(&k.2)).collect();
                    if let Some(m) = save_keys_xlsx(sh, &keys) {
                        self.msg = Some(m);
                    }
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let n = self.bulk.iter().filter(|b| b.1).count();
                if ui.add_enabled(n > 0, egui::Button::new(tr!("Anahtarları Oluştur ({n})", n = n))).clicked() {
                    self.msg = Some(self.create_bulk(sh));
                }
            });
        });
    }

    /// Okunan adları listeler; anahtarı olanlar (seçenek kapalıysa) seçilmez. Listede tekrar eden adlar
    /// kalır (aynı adlı iki öğretmen olabilir) ve işaretlenir.
    fn set_bulk(&mut self, sh: &SharedRef, names: Vec<String>) {
        let existing: std::collections::HashSet<String> = lock(sh).data.keys.iter().map(|k| k.teacher.trim().to_lowercase()).collect();
        self.bulk = names
            .into_iter()
            .map(|n| {
                let on = self.bulk_dups || !existing.contains(&n.trim().to_lowercase());
                (n, on)
            })
            .collect();
    }

    fn create_bulk(&mut self, sh: &SharedRef) -> (bool, String) {
        let names: Vec<String> = self.bulk.iter().filter(|b| b.1).map(|b| b.0.trim().to_string()).filter(|n| !n.is_empty()).collect();
        if names.is_empty() {
            return (false, tr!("Listeden en az bir öğretmen seçin.").into());
        }
        let mut s = lock(sh);
        let mut ids = Vec::new();
        for teacher in &names {
            let id = s.next_id();
            s.data.keys.push(KeyEntry {
                id,
                teacher: teacher.clone(),
                kind: KeyKind::Mobile { secret: totp::generate_secret() },
                created: Local::now().naive_local(),
                admin: false,
            });
            ids.push(id);
        }
        s.save();
        s.push_bundles();
        s.log(tr!("📱 Toplu mobil anahtar oluşturuldu: {n} öğretmen", n = names.len()));
        drop(s);
        self.bulk.clear();
        self.bulk_text.clear();
        self.bulk_created = ids;
        (
            true,
            tr!(
                "{n} öğretmen için mobil anahtar oluşturuldu. QR kodlarını ZIP olarak indirebilir ya da listeyi Excel'e aktarabilirsiniz.",
                n = names.len()
            ),
        )
    }

    fn usb_tab(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        egui::Frame::default()
            .fill(Color32::WHITE)
            .stroke(egui::Stroke::new(1.0_f32, Color32::from_gray(200)))
            .inner_margin(6.0)
            .show(ui, |ui| {
                ui.set_min_height(230.0);
                ui.set_width(ui.available_width());
                egui::ScrollArea::vertical().max_height(230.0).show(ui, |ui| {
                    egui::Grid::new("disks").striped(true).num_columns(5).min_col_width(60.0).show(ui, |ui| {
                        for h in [tr!("Sürücü"), tr!("Disk Adı"), tr!("Dosya Sistemi"), tr!("Boyut"), tr!("Tür")] {
                            ui.label(RichText::new(h).strong());
                        }
                        ui.end_row();
                        let mut any = false;
                        for d in self.disks.iter().filter(|d| self.show_all || d.removable) {
                            any = true;
                            let sel = self.sel_disk.as_ref() == Some(&d.mount);
                            if ui.selectable_label(sel, d.mount.display().to_string()).clicked() {
                                self.sel_disk = Some(d.mount.clone());
                            }
                            ui.label(&d.name);
                            ui.label(&d.fs);
                            ui.label(human_size(d.total));
                            ui.label(if d.removable { tr!("Çıkarılabilir") } else { tr!("Sabit") });
                            ui.end_row();
                        }
                        if !any {
                            ui.weak(tr!("Takılı USB bellek bulunamadı. USB belleği takıp \"Yenile\"ye basın."));
                            ui.end_row();
                        }
                    });
                });
            });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(tr!("Öğretmen adı:"));
            ui.add(egui::TextEdit::singleline(&mut self.teacher).desired_width(f32::INFINITY));
        });
        ui.weak(tr!(
            "Seçilen USB belleğin köküne \"{dosya}\" dosyası yazılır. Bu USB takıldığında kilitli bilgisayarların kilidi açılır.",
            dosya = USB_KEY_FILE
        ));
        status_line(ui, &self.msg);
        ui.separator();
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.show_all, tr!("Tüm diskleri göster"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr!("Anahtar Oluştur")).clicked() {
                    self.msg = Some(self.create_usb(sh));
                }
                if ui.button(tr!("Yenile")).clicked() {
                    self.refresh_disks();
                }
            });
        });
    }

    fn create_usb(&mut self, sh: &SharedRef) -> (bool, String) {
        let teacher = self.teacher.trim().to_string();
        if teacher.is_empty() {
            return (false, tr!("Öğretmen adını girin.").into());
        }
        let Some(mount) = self.sel_disk.clone() else {
            return (false, tr!("Listeden bir disk seçin.").into());
        };
        let paths = [mount.join(USB_KEY_FILE), mount.join(OLD_USB_KEY_FILE)];
        let old_hashes: Vec<String> =
            paths.iter().filter_map(|p| std::fs::read_to_string(p).ok()).map(|t| sha256_hex(t.trim().as_bytes())).collect();
        let token = random_token(32);
        for path in &paths {
            if let Err(e) = std::fs::write(path, &token) {
                return (false, tr!("Anahtar dosyası yazılamadı: {hata}", hata = e));
            }
        }
        let disk = self
            .disks
            .iter()
            .find(|d| d.mount == mount)
            .map(|d| if d.name.is_empty() { d.mount.display().to_string() } else { d.name.clone() })
            .unwrap_or_default();
        let mut s = lock(sh);
        s.data.keys.retain(|k| !matches!(&k.kind, KeyKind::Usb { token_hash, .. } if old_hashes.contains(token_hash)));
        let id = s.next_id();
        s.data.keys.push(KeyEntry {
            id,
            teacher: teacher.clone(),
            kind: KeyKind::Usb { token_hash: sha256_hex(token.as_bytes()), disk },
            created: Local::now().naive_local(),
            admin: false,
        });
        s.save();
        s.push_bundles();
        s.log(tr!("🔑 USB anahtar oluşturuldu: {ogretmen}", ogretmen = teacher));
        self.teacher.clear();
        (true, tr!("USB anahtar oluşturuldu ve tüm bilgisayarlara gönderildi ({ogretmen}).", ogretmen = teacher))
    }

    fn mobile_tab(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(tr!("Öğretmen adı:"));
            ui.add(egui::TextEdit::singleline(&mut self.teacher).desired_width(320.0));
        });
        ui.horizontal(|ui| {
            ui.label(tr!("Anahtar türü:"));
            ui.radio_value(&mut self.admin, false, tr!("👩‍🏫 Öğretmen"))
                .on_hover_text(tr!("Kilit açma kodu; telefondan istediği sınıfın kilidini açar / kilitler"));
            ui.radio_value(&mut self.admin, true, tr!("🛡 Yönetici")).on_hover_text(tr!(
                "Öğretmen yetkilerine ek olarak telefondan duyuru, bildirim, resim/video gönderir ve panelin ayarlarını değiştirir"
            ));
        });
        ui.add_space(6.0);
        ui.weak(tr!(
            "Öğretmene özel bir mobil anahtar (şifre) üretilir. Öğretmen bu anahtarı telefonundaki \
             \"KilitX Mobil\" uygulamasına bir kez girer; uygulama her 30 saniyede değişen 5 haneli bir kod gösterir. \
             Kilit ekranındaki \"Mobil Kod\" alanına bu kod yazılınca kilit açılır.\n\
             Anahtarı elle yazmak yerine \"QR kodu göster\" ile telefona okutabilirsiniz.\n\
             Kod, yönetim bilgisayarına bağlı olmayan öğrenci bilgisayarlarında da çalışır. \
             Telefonun, bu bilgisayarın ve öğrenci bilgisayarlarının saati doğru olmalıdır."
        ));
        let mut want_qr = None;
        if let Some((teacher, secret, id, admin)) = &self.new_mobile {
            ui.add_space(8.0);
            egui::Frame::group(ui.style()).inner_margin(12.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(if *admin {
                        tr!("{ogretmen} için yönetici mobil anahtarı:", ogretmen = teacher)
                    } else {
                        tr!("{ogretmen} için öğretmen mobil anahtarı:", ogretmen = teacher)
                    });
                    ui.label(RichText::new(secret).monospace().size(28.0).strong().color(Color32::from_rgb(30, 90, 170)));
                    ui.horizontal(|ui| {
                        if ui.button(tr!("📋 Kopyala")).clicked() {
                            ui.ctx().copy_text(secret.clone());
                        }
                        if ui.button(tr!("🔳 QR kodu göster")).clicked() {
                            want_qr = Some((teacher.clone(), secret.clone(), *id, *admin));
                        }
                        ui.label(tr!("Şu anki kod: {kod}", kod = totp::code_at(secret, totp::step_of(totp::unix_now()))));
                    });
                    ui.weak(tr!("Uygulamadaki kod ile buradaki kodun aynı olduğunu kontrol edin."));
                });
            });
            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        }
        if let Some((teacher, secret, id, admin)) = want_qr {
            self.open_qr(ui.ctx(), sh, &teacher, &secret, id, admin);
        }
        status_line(ui, &self.msg);
        ui.separator();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(tr!("Mobil Anahtar Oluştur")).clicked() {
                self.msg = Some(self.create_mobile(sh));
            }
        });
    }

    fn create_mobile(&mut self, sh: &SharedRef) -> (bool, String) {
        let teacher = self.teacher.trim().to_string();
        if teacher.is_empty() {
            return (false, tr!("Öğretmen adını girin.").into());
        }
        let secret = totp::generate_secret();
        let mut s = lock(sh);
        let id = s.next_id();
        s.data.keys.push(KeyEntry {
            id,
            teacher: teacher.clone(),
            kind: KeyKind::Mobile { secret: secret.clone() },
            created: Local::now().naive_local(),
            admin: self.admin,
        });
        s.save();
        s.push_bundles();
        s.log(if self.admin {
            tr!("📱 Mobil anahtar oluşturuldu: {ogretmen} (yönetici)", ogretmen = teacher)
        } else {
            tr!("📱 Mobil anahtar oluşturuldu: {ogretmen}", ogretmen = teacher)
        });
        self.teacher.clear();
        self.new_mobile = Some((teacher.clone(), secret, id, self.admin));
        (true, tr!("Mobil anahtar oluşturuldu ({ogretmen}). Anahtarı öğretmenin telefonundaki uygulamaya girin.", ogretmen = teacher))
    }

    fn list_tab(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        let keys = lock(sh).data.keys.clone();
        if keys.is_empty() {
            ui.add_space(20.0);
            ui.vertical_centered(|ui| {
                ui.label(tr!("Kayıtlı anahtar yok."));
                ui.weak(tr!("Anahtar eklemeden kilitli bilgisayarlar yalnızca bu panelden açılabilir."));
            });
            return;
        }
        let mut delete = None;
        let mut want_qr = None;
        // Liste kaydırılır; alttaki butonlar, uyarı ve durum satırı için yer bırakılır
        // (anahtar çok olunca pencere ekrandan taşmasın).
        let list_h = (ui.available_height() - 120.0).max(120.0);
        egui::ScrollArea::vertical().max_height(list_h).id_salt("keylist_scroll").show(ui, |ui| {
            egui::Grid::new("keylist").striped(true).num_columns(4).min_col_width(90.0).show(ui, |ui| {
                for h in [tr!("Öğretmen"), tr!("Tür"), tr!("Oluşturulma"), ""] {
                    ui.label(RichText::new(h).strong());
                }
                ui.end_row();
                for k in &keys {
                    ui.label(&k.teacher);
                    match &k.kind {
                        KeyKind::Mobile { secret } if self.reveal == Some(k.id) => {
                            ui.label(RichText::new(secret).monospace())
                        }
                        _ => ui.label(k.kind_label()),
                    };
                    ui.label(k.created.format("%d.%m.%Y %H:%M").to_string());
                    ui.horizontal(|ui| {
                        if let KeyKind::Mobile { secret } = &k.kind {
                            let showing = self.reveal == Some(k.id);
                            if ui.button(if showing { tr!("🙈 Gizle") } else { tr!("👁 Göster") }).clicked() {
                                self.reveal = if showing { None } else { Some(k.id) };
                            }
                            if ui.button(tr!("🔳 QR kodu göster")).on_hover_text(tr!("Öğretmen telefonuna okutarak anahtarı ekler")).clicked() {
                                want_qr = Some((k.teacher.clone(), secret.clone(), k.id, k.admin));
                            }
                        }
                        if ui.button(tr!("🗑 Sil")).clicked() {
                            delete = Some(k.id);
                        }
                    });
                    ui.end_row();
                }
            });
        });
        if let Some((teacher, secret, id, admin)) = want_qr {
            self.open_qr(ui.ctx(), sh, &teacher, &secret, id, admin);
        }
        ui.separator();
        ui.horizontal(|ui| {
            let all = mobile_keys(sh);
            let keys: Vec<MobileRow> = all.iter().filter(|k| self.zip_admins || !k.3).cloned().collect();
            if ui
                .add_enabled(!keys.is_empty(), egui::Button::new(tr!("📦 QR kodlarını ZIP indir ({n})", n = keys.len())))
                .on_hover_text(tr!("Her mobil anahtarın QR kodu, altında öğretmenin adı yazan ayrı bir PNG; dosya adları öğretmen adlarıdır, aynı adlar numaralanır"))
                .clicked()
            {
                if let Some(m) = save_qr_zip(sh, &keys, &zip_file_name()) {
                    self.msg = Some(m);
                }
            }
            if ui
                .add_enabled(!keys.is_empty(), egui::Button::new(tr!("📊 Excel'e aktar ({n})", n = keys.len())))
                .on_hover_text(tr!("Mobil anahtarlar .xlsx dosyasına yazılır: öğretmen adı soyadı ve anahtar ayrı sütunlarda"))
                .clicked()
            {
                if let Some(m) = save_keys_xlsx(sh, &keys) {
                    self.msg = Some(m);
                }
            }
            if all.iter().any(|k| k.3) {
                ui.checkbox(&mut self.zip_admins, tr!("Yönetici anahtarlarını da ekle"));
            }
        });
        ui.colored_label(
            Color32::from_rgb(190, 110, 20),
            tr!("⚠ QR kodlar ve Excel listesi anahtarların kendisidir: dosyaları yalnızca ilgili öğretmenlerle paylaşın, işiniz bitince silin."),
        );
        if let Some(id) = delete {
            let mut s = lock(sh);
            s.data.keys.retain(|k| k.id != id);
            self.qr = None;
            s.save();
            s.push_bundles();
            self.msg = Some((true, tr!("Anahtar silindi.").into()));
        }
        status_line(ui, &self.msg);
    }
}
