//! Ayarlar → "📱 Mobil" sekmesi: mobil bulutun (Firebase) tüm ayarları.

use std::sync::mpsc::{channel, Receiver};

use eframe::egui::{self, Color32, RichText};
use kilitx_common::bulut::{clean_db_host, DATABASE_URL};
use kilitx_common::tr;

use crate::bulut::{self, BulutConfig, FILE_DAYS, LOG_DAYS};
use crate::state::{lock, SharedRef};
use crate::widgets::{section, status_line};

/// Okulun kendi veritabanına yüklenecek güvenlik kuralları (depodaki dosyanın aynısı).
const RULES: &str = include_str!("../../bulut/database.rules.json");

#[derive(Clone, Copy, PartialEq)]
enum Confirm {
    Wipe,
    Renew,
}

#[derive(Default)]
pub struct CloudForm {
    /// Kendi veritabanı seçili
    own: bool,
    url: String,
    /// Süren bağlantı denemesi: (denenen adres, başarılıysa bu adrese geçilsin mi)
    test: Option<(String, bool, Receiver<Result<(), String>>)>,
    confirm: Option<Confirm>,
    msg: Option<(bool, String)>,
}

impl CloudForm {
    pub fn load(cfg: &BulutConfig) -> CloudForm {
        let url = if cfg.db.is_empty() { String::new() } else { format!("https://{}", cfg.db) };
        CloudForm { own: !cfg.db.is_empty(), url, ..Default::default() }
    }

    pub fn preview(&mut self) {
        self.own = true;
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        self.poll_test(ui.ctx(), sh);
        bridge(ui, sh);
        status_line(ui, &self.msg);
        self.database(ui, sh);
        self.retention(ui, sh);
        self.data(ui, sh);
        add_phone(ui);
    }

    fn start_test(&mut self, ctx: &egui::Context, host: String, apply: bool) {
        let (tx, rx) = channel();
        let (h, ctx) = (host.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(bulut::test_db(&h));
            ctx.request_repaint();
        });
        self.test = Some((host, apply, rx));
        self.msg = None;
    }

    fn poll_test(&mut self, ctx: &egui::Context, sh: &SharedRef) {
        let Some((host, apply, rx)) = &self.test else { return };
        let Ok(res) = rx.try_recv() else {
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
            return;
        };
        let (host, apply) = (host.clone(), *apply);
        self.test = None;
        self.msg = Some(match res {
            Err(e) => (false, tr!("Veritabanı kullanılamıyor: {hata}", hata = e)),
            Ok(()) if !apply => (true, tr!("Bağlantı ve güvenlik kuralları sorunsuz.").into()),
            Ok(()) => {
                let mut s = lock(sh);
                s.data.bulut.ensure_ids();
                s.data.bulut.move_to(host);
                s.save();
                s.push_bundles();
                s.log(tr!("📱 Mobil bulut veritabanı değiştirildi"));
                (true, tr!("Veritabanı değiştirildi. Telefonlarda anahtarların QR kodunu yeniden okutun.").into())
            }
        });
    }

    fn database(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        section(ui, tr!("Firebase veritabanı"), |ui| {
            let current = lock(sh).data.bulut.db.clone();
            let shown = if current.is_empty() { DATABASE_URL.to_string() } else { format!("https://{current}") };
            ui.label(tr!("Kullanılan: {adres}", adres = shown));
            ui.radio_value(&mut self.own, false, tr!("KilitX'in ortak veritabanı (kurulum gerekmez)"));
            ui.radio_value(&mut self.own, true, tr!("Okulun kendi Firebase veritabanı"));
            let mut host = Some(String::new());
            if self.own {
                ui.horizontal(|ui| {
                    ui.label(tr!("Adres:"));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.url)
                            .hint_text("https://okulum-default-rtdb.europe-west1.firebasedatabase.app")
                            .desired_width(f32::INFINITY),
                    );
                });
                host = clean_db_host(&self.url).filter(|h| !h.is_empty());
                ui.weak(tr!(
                    "Ortak veritabanında aynı anda yaklaşık 100 bağlantı sınırı tüm okullarca paylaşılır. Kendi \
                     veritabanınız için: Firebase konsolunda proje açın, Realtime Database oluşturun (kilitli modda), \
                     Kurallar sekmesine aşağıdaki kuralları yapıştırıp yayınlayın ve veritabanının adresini buraya yazın."
                ));
                ui.horizontal(|ui| {
                    if ui.button(tr!("🌐 Firebase konsolunu aç")).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab("https://console.firebase.google.com/"));
                    }
                    if ui.button(tr!("📋 Güvenlik kurallarını kopyala")).clicked() {
                        ui.ctx().copy_text(RULES.to_string());
                        self.msg = Some((true, tr!("Güvenlik kuralları panoya kopyalandı.").into()));
                    }
                });
                if host.is_none() && !self.url.trim().is_empty() {
                    ui.colored_label(
                        Color32::from_rgb(190, 40, 40),
                        tr!("Geçerli bir Firebase adresi yazın (….firebasedatabase.app ya da ….firebaseio.com)."),
                    );
                }
            }
            let busy = self.test.is_some();
            let changed = host.as_ref().is_some_and(|h| *h != current);
            let mut action = None;
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy && host.is_some(), egui::Button::new(tr!("🔌 Bağlantıyı dene"))).clicked() {
                    action = Some(false);
                }
                if ui.add_enabled(!busy && changed, egui::Button::new(tr!("💾 Dene ve bu veritabanına geç"))).clicked() {
                    action = Some(true);
                }
                if busy {
                    ui.spinner();
                    ui.weak(tr!("Deneniyor…"));
                }
            });
            if changed {
                ui.colored_label(
                    Color32::from_rgb(190, 110, 20),
                    tr!(
                        "Geçince eski veritabanındaki veriler silinir. Önce öğrenci bilgisayarlarını ve telefonlardaki \
                         uygulamayı 1.21 ya da sonrasına güncelleyin; eski sürümler yeni adresi bilmez. Telefonlarda QR \
                         kodları yeniden okutulmalıdır, 5 haneli kodlar çalışmaya devam eder."
                    ),
                );
            }
            if let (Some(apply), Some(h)) = (action, host) {
                self.start_test(ui.ctx(), h, apply);
            }
        });
    }

    fn retention(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        section(ui, tr!("Saklama süreleri"), |ui| {
            let (mut log, mut file) = {
                let s = lock(sh);
                (s.data.bulut.log_days(), s.data.bulut.file_days())
            };
            let mut changed = false;
            egui::Grid::new("bulut_sure").num_columns(2).show(ui, |ui| {
                ui.label(tr!("Telefondan yapılan değişiklikler:"));
                changed |= ui.add(egui::DragValue::new(&mut log).range(LOG_DAYS).suffix(tr!(" gün"))).changed();
                ui.end_row();
                ui.label(tr!("Telefondan gönderilen dosya ve medya:"));
                changed |= ui.add(egui::DragValue::new(&mut file).range(FILE_DAYS).suffix(tr!(" gün"))).changed();
                ui.end_row();
            });
            ui.weak(tr!(
                "Süresi geçen kayıtları bu panel açıkken buluttan siler. Bu süre içinde hiç açılmayan bilgisayarlar \
                 gönderilen dosyayı buluttan alamaz."
            ));
            if changed {
                let mut s = lock(sh);
                s.data.bulut.log_days = log;
                s.data.bulut.file_days = file;
                s.save();
            }
        });
    }

    fn data(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        section(ui, tr!("Buluttaki veriler"), |ui| {
            let (sid, waiting) = {
                let s = lock(sh);
                (s.data.bulut.school_id.clone(), !s.data.bulut.to_wipe.is_empty())
            };
            ui.label(tr!("Okul kimliği: {kimlik}", kimlik = sid));
            ui.horizontal(|ui| {
                if ui.button(tr!("🗑 Buluttaki verileri sil")).clicked() {
                    self.confirm = Some(Confirm::Wipe);
                }
                if ui.button(tr!("🔄 Okul kimliğini yenile")).clicked() {
                    self.confirm = Some(Confirm::Renew);
                }
            });
            if let Some(c) = self.confirm {
                ui.colored_label(Color32::from_rgb(190, 110, 20), match c {
                    Confirm::Wipe => tr!(
                        "Bekleyen komutlar, bilgisayar durumları ve bilgisayarların henüz indirmediği dosyalar silinsin mi? \
                         Köprü açıksa gerekli kayıtlar hemen yeniden yazılır; telefonlar çalışmaya devam eder."
                    ),
                    Confirm::Renew => tr!(
                        "Yeni okul kimliği üretilsin mi? Tüm telefonların bulut erişimi kesilir ve QR kodlarının yeniden \
                         okutulması gerekir. Eski QR kodlar yayıldıysa kullanın. 5 haneli kodlar çalışmaya devam eder."
                    ),
                });
                ui.horizontal(|ui| {
                    if ui.button(tr!("Evet")).clicked() {
                        let mut s = lock(sh);
                        self.msg = Some((true, match c {
                            Confirm::Wipe => {
                                s.data.bulut.wipe_current();
                                tr!("Buluttaki veriler birkaç saniye içinde silinecek.").into()
                            }
                            Confirm::Renew => {
                                s.data.bulut.renew_school();
                                s.push_bundles();
                                s.log(tr!("📱 Okul kimliği yenilendi"));
                                tr!("Okul kimliği yenilendi. Telefonlarda anahtarların QR kodunu yeniden okutun.").into()
                            }
                        }));
                        s.save();
                        self.confirm = None;
                    }
                    if ui.button(tr!("Vazgeç")).clicked() {
                        self.confirm = None;
                    }
                });
            }
            if let Some(e) = bulut::status().wipe_error {
                ui.colored_label(Color32::from_rgb(190, 40, 40), tr!("Eski veriler silinemedi, yeniden denenecek: {hata}", hata = e));
            } else if waiting {
                ui.weak(tr!("Siliniyor…"));
            }
        });
    }
}

/// Köprüyü açma / kapama, durum ve telefonlara anahtar ekleme.
fn bridge(ui: &mut egui::Ui, sh: &SharedRef) {
    section(ui, tr!("Telefondan kilit açma ve yönetim"), |ui| {
        let mut on = lock(sh).data.bulut.enabled;
        if ui.checkbox(&mut on, RichText::new(tr!("Mobil bulut köprüsü açık")).strong()).changed() {
            let mut s = lock(sh);
            s.data.bulut.enabled = on;
            s.data.bulut.ensure_ids();
            s.save();
            // Bilgisayarlar okul kimliğini ve ortak anahtarı paketle alır.
            s.push_bundles();
            s.log(if on { tr!("📱 Mobil bulut köprüsü açıldı") } else { tr!("📱 Mobil bulut köprüsü kapatıldı") });
        }
        ui.label(tr!(
            "Açıkken öğretmenler KilitX Mobil uygulamasından (telefon ya da labkilit.web.app) istedikleri sınıfın \
             kilidini internet üzerinden açar veya kilitler. Yönetici anahtarı olanlar ayrıca mesaj, zil, kapatma, \
             uyandırma, duyuru, bildirim, kilit ekranı resmi / videosu gönderir ve buradaki ayarları değiştirir."
        ));
        ui.weak(tr!(
            "Öğrenci bilgisayarları komutları Google Firebase üzerinden doğrudan alır; bu panelin açık olması gerekmez. \
             Telefondan yapılan ayar değişiklikleri bilgisayarlara hemen uygulanır, panel açılınca buraya da işlenir. \
             Bilgisayarların internete çıkabilmesi ve bu panele köprü açıldıktan sonra en az bir kez bağlanmış olması \
             gerekir. Tüm veri mobil anahtarlarla şifrelidir; Firebase içeriği okuyamaz. Uzak masaüstü, dosya \
             transferi, güncelleme ve kurulum telefondan yapılmaz."
        ));
    });
    section(ui, tr!("Durum"), |ui| {
        let st = crate::bulut::status();
        let enabled = lock(sh).data.bulut.enabled;
        if !enabled {
            ui.weak(tr!("Köprü kapalı."));
        } else if let Some(e) = &st.error {
            ui.colored_label(Color32::from_rgb(190, 40, 40), format!("⚠ {e}"));
        } else if let Some(t) = st.last_ok {
            ui.colored_label(Color32::from_rgb(30, 130, 60), tr!("✔ Bağlı — son eşitleme {saat}", saat = t.format("%H:%M:%S")));
        } else {
            ui.weak(tr!("Bağlanıyor…"));
        }
        ui.label(tr!("Telefondan gelen ve bu oturumda işlenen değişiklik: {n}", n = st.applied));
        if let Some(c) = &st.last_change {
            ui.label(tr!("Son değişiklik: {degisiklik}", degisiklik = c));
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
    });
}

fn add_phone(ui: &mut egui::Ui) {
    section(ui, tr!("Telefonlara anahtar ekleme"), |ui| {
        ui.label(tr!(
            "🔑 Anahtarlar penceresinde öğretmen ya da yönetici mobil anahtarı oluşturun ve \"QR kodu göster\" ile \
             telefona okutun. Bu sürümden önce eklenen anahtarlarda QR kodu bir kez yeniden okutulmalıdır \
             (eski QR kodunda okul kimliği yoktur; 5 haneli kod yine çalışır)."
        ));
    });
}
