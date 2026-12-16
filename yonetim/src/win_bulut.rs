//! Ayarlar → "📱 Mobil" sekmesi: mobil bulutun (Firebase) tüm ayarları.

use std::sync::mpsc::{channel, Receiver, TryRecvError};

use eframe::egui::{self, Color32, RichText};
use kilitx_common::bulut::clean_db_host;
use kilitx_common::{tr, VERSION};

use crate::bulut::{self, BulutConfig, FILE_DAYS, LOG_DAYS};
use crate::state::{lock, SharedRef};
use crate::web_yayin::{self, ServiceKey};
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
    url: String,
    /// Süren bağlantı denemesi: (denenen adres, başarılıysa bu adrese geçilsin mi)
    test: Option<(String, bool, Receiver<Result<(), String>>)>,
    confirm: Option<Confirm>,
    msg: Option<(bool, String)>,
    /// "Buluttaki veriler" bölümünün sonucu
    data_msg: Option<(bool, String)>,
    /// Gösterilen bağlantı QR kodu: (bağlantı, resim, PNG)
    qr: Option<(String, egui::TextureHandle, Vec<u8>)>,
    qr_msg: Option<(bool, String)>,
    text: crate::win_metin::TextBox,
    web: WebForm,
}

/// Web uygulamasını okulun kendi Firebase Hosting sitesinde yayınlama.
#[derive(Default)]
struct WebForm {
    key: Option<ServiceKey>,
    pasted: String,
    sites: Vec<String>,
    site: String,
    confirm: bool,
    busy: Option<(String, Receiver<WebEvent>)>,
    msg: Option<(bool, String)>,
}

enum WebEvent {
    Progress(String),
    Sites(Result<Vec<String>, String>),
    Published(String, Result<(), String>),
}

impl CloudForm {
    pub fn load(cfg: &BulutConfig) -> CloudForm {
        let url = if cfg.db.is_empty() { String::new() } else { format!("https://{}", cfg.db) };
        CloudForm { url, web: WebForm::load(cfg), ..Default::default() }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        self.poll_test(ui.ctx(), sh);
        // Veritabanı bağlanmadan köprü açılamaz; ilk adım en üstte durur.
        if lock(sh).data.bulut.db.is_empty() {
            self.database(ui, sh);
            bridge(ui, sh);
        } else {
            bridge(ui, sh);
            self.database(ui, sh);
        }
        self.phones(ui, sh);
        self.retention(ui, sh);
        self.data(ui, sh);
        self.web.ui(ui, sh);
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
                let first = s.data.bulut.db.is_empty();
                s.data.bulut.ensure_ids();
                s.data.bulut.move_to(host);
                s.save();
                s.push_bundles();
                s.log(tr!("📱 Mobil bulut veritabanı değiştirildi"));
                (true, match (first, s.data.bulut.enabled) {
                    (true, false) => tr!("Veritabanı bağlandı. Şimdi \"Mobil bulut köprüsü açık\" kutusunu işaretleyin, sonra aşağıdaki bağlantı QR kodunu telefonlara okutun.").into(),
                    (true, true) => tr!("Veritabanı bağlandı. Aşağıdaki bağlantı QR kodunu telefonlara okutun.").into(),
                    _ => tr!("Veritabanı değiştirildi. Aşağıdaki bağlantı QR kodunu telefonlara okutun.").into(),
                })
            }
        });
    }

    fn database(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        section(ui, tr!("Okulun Firebase veritabanı"), |ui| {
            let (current, was_shared) = {
                let b = &lock(sh).data.bulut;
                (b.db.clone(), b.db.is_empty() && b.enabled)
            };
            if was_shared {
                ui.colored_label(
                    Color32::from_rgb(190, 110, 20),
                    tr!(
                        "KilitX'in ortak veritabanı kaldırıldı; her okul kendi ücretsiz veritabanını kullanır. Telefondan \
                         internet üzerinden yönetim, aşağıdaki adımları tamamlayınca yeniden çalışır. 5 haneli kodlar ve USB \
                         anahtarlar bundan etkilenmez."
                    ),
                );
            }
            if current.is_empty() {
                ui.label(tr!("Telefondan yönetim için okulun kendi Firebase veritabanı gerekir. Ücretsizdir, yaklaşık 5 dakika sürer:"));
                self.setup_steps(ui);
            } else {
                ui.label(tr!("Kullanılan: {adres}", adres = format!("https://{current}")));
                egui::CollapsingHeader::new(tr!("Yeni veritabanı nasıl oluşturulur?")).show(ui, |ui| self.setup_steps(ui));
            }
            ui.horizontal(|ui| {
                ui.label(tr!("Adres:"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.url)
                        .hint_text("https://okulum-default-rtdb.europe-west1.firebasedatabase.app")
                        .desired_width(f32::INFINITY),
                );
            });
            let host = clean_db_host(&self.url).filter(|h| !h.is_empty());
            if host.is_none() && !self.url.trim().is_empty() {
                ui.colored_label(
                    Color32::from_rgb(190, 40, 40),
                    tr!("Geçerli bir Firebase adresi yazın (….firebasedatabase.app ya da ….firebaseio.com)."),
                );
            }
            let busy = self.test.is_some();
            let changed = host.as_ref().is_some_and(|h| *h != current);
            let mut action = None;
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy && host.is_some(), egui::Button::new(tr!("🔌 Bağlantıyı dene"))).clicked() {
                    action = Some(false);
                }
                if ui.add_enabled(!busy && changed, egui::Button::new(if current.is_empty() { tr!("💾 Dene ve bağla") } else { tr!("💾 Dene ve bu veritabanına geç") })).clicked() {
                    action = Some(true);
                }
                if busy {
                    ui.spinner();
                    ui.weak(tr!("Deneniyor…"));
                }
            });
            status_line(ui, &self.msg);
            if changed && !current.is_empty() {
                ui.colored_label(
                    Color32::from_rgb(190, 110, 20),
                    tr!(
                        "Geçince eski veritabanındaki veriler silinir. Önce öğrenci bilgisayarlarını ve telefonlardaki \
                         uygulamayı güncelleyin; eski sürümler yeni adresi bilmez. Geçtikten sonra bağlantı QR kodu \
                         telefonlara okutulmalıdır, 5 haneli kodlar çalışmaya devam eder."
                    ),
                );
            }
            if let (Some(apply), Some(h)) = (action, host) {
                self.start_test(ui.ctx(), h, apply);
            }
        });
    }

    /// Firebase hesabı açmaktan veritabanının adresini almaya kadar adımlar.
    fn setup_steps(&mut self, ui: &mut egui::Ui) {
        ui.label(tr!(
            "1. Firebase konsolunu açıp Google hesabıyla giriş yapın. Ayrı bir üyelik gerekmez; Google hesabınız yoksa giriş \
             sayfasındaki \"Hesap oluşturun\" ile ücretsiz açın. Okula ait bir hesap kullanmanız önerilir."
        ));
        if ui.button(tr!("🌐 Firebase konsolunu aç")).clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab("https://console.firebase.google.com/"));
        }
        ui.label(tr!(
            "2. \"Proje oluştur\"a (Create a project) basıp bir ad yazın, ör. okul adı. Google Analytics'i kapatabilirsiniz. \
             Ücretsiz Spark planı yeterlidir, kart bilgisi istenmez."
        ));
        ui.label(tr!(
            "3. Sol menüde Realtime Database'i bulun (Firestore değil) ve \"Veritabanı oluştur\"a (Create Database) basın. \
             Konum olarak Belçika'yı (europe-west1), sonra \"Kilitli modda başlat\"ı (locked mode) seçin."
        ));
        ui.label(tr!(
            "4. Aşağıdaki düğmeyle kuralları kopyalayın. Konsolda \"Kurallar\" (Rules) sekmesindeki metnin tamamını silip \
             kopyaladığınızı yapıştırın ve \"Yayınla\"ya (Publish) basın."
        ));
        if ui.button(tr!("📋 Güvenlik kurallarını kopyala")).clicked() {
            ui.ctx().copy_text(RULES.to_string());
            self.msg = Some((true, tr!("Güvenlik kuralları panoya kopyalandı.").into()));
        }
        ui.label(tr!(
            "5. \"Veri\" (Data) sekmesinin üstündeki https:// ile başlayan adresi kopyalayıp aşağıya yapıştırın ve \
             \"Dene ve bağla\"ya basın. Bir adım eksikse panel söyler."
        ));
        ui.add_space(6.0);
    }

    /// Bulut ayarlarını telefonlara veren bağlantı QR kodu ve yeni anahtar ekleme.
    fn phones(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        section(ui, tr!("Telefonları bağlama"), |ui| {
            let (uri, school) = {
                let s = lock(sh);
                (s.data.bulut.connection_uri(), s.data.school.name.clone())
            };
            ui.label(tr!(
                "Anahtarı olan telefonlar: KilitX Mobil'de ⚙ Ayarlar → \"Bağlantı QR kodunu okut\" ile aşağıdaki kodu okutun. \
                 Veritabanı adresi ve okul kimliği telefona geçer, telefondaki anahtarlar okula kendiliğinden bağlanır. Tüm \
                 öğretmenler aynı kodu kullanır; uygulama 1.22 ya da sonrası olmalıdır."
            ));
            match uri {
                None => {
                    self.qr = None;
                    ui.weak(tr!("QR kod, veritabanı bağlanıp köprü açılınca gösterilir."));
                }
                Some(uri) => {
                    // Okul kimliği ya da veritabanı değiştiyse açık duran kod da yenilenir.
                    let stale = self.qr.as_ref().is_some_and(|q| q.0 != uri);
                    let label = if self.qr.is_some() { tr!("Bağlantı QR kodunu gizle") } else { tr!("🔳 Bağlantı QR kodunu göster") };
                    let clicked = ui.button(label).clicked();
                    if clicked && self.qr.is_some() {
                        self.qr = None;
                    } else if clicked || stale {
                        self.qr_msg = None;
                        self.qr = crate::win_keys::qr_texture(ui.ctx(), &uri, &school).map(|(tex, png)| (uri, tex, png));
                    }
                    if let Some((_, tex, png)) = &self.qr {
                        let [w, h] = tex.size();
                        ui.add(egui::Image::new(tex).fit_to_exact_size(egui::vec2(240.0, 240.0 * h as f32 / w.max(1) as f32)));
                        if ui.button(tr!("💾 PNG olarak kaydet")).clicked() {
                            let dlg = rfd::FileDialog::new().set_title(tr!("QR kodu kaydet")).set_file_name("KilitX-baglanti.png");
                            if let Some(p) = dlg.add_filter(tr!("PNG resmi"), &["png"]).save_file() {
                                self.qr_msg = Some(match std::fs::write(&p, png) {
                                    Ok(()) => (true, tr!("QR kod kaydedildi: {dosya}", dosya = p.display())),
                                    Err(e) => (false, tr!("Kaydedilemedi: {hata}", hata = e)),
                                });
                            }
                        }
                        ui.weak(tr!(
                            "Kaydedilen resmi öğretmenlere gönderebilirsiniz; telefonda \"QR kod resmi yükle\" ile seçilir. Kod anahtar \
                             içermez ve tek başına kilit açmaz, yine de öğrencilerle paylaşmayın: okul kimliğini bilen biri \
                             buluttaki kayıtları silebilir."
                        ));
                        status_line(ui, &self.qr_msg);
                        if let Some((uri, ..)) = &self.qr {
                            self.text.ui(ui, uri);
                        }
                    }
                }
            }
            ui.add_space(4.0);
            ui.label(tr!(
                "Anahtarı olmayan telefonlar: 🔑 Anahtarlar penceresinde mobil anahtar oluşturup \"QR kodu göster\" ile okutun; \
                 bu kod bulut ayarlarını da taşır."
            ));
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
                        "Yeni okul kimliği üretilsin mi? Tüm telefonların bulut erişimi kesilir ve yeni bağlantı QR \
                         kodunun okutulması gerekir. Eski QR kodlar yayıldıysa kullanın. 5 haneli kodlar çalışmaya devam eder."
                    ),
                });
                ui.horizontal(|ui| {
                    if ui.button(tr!("Evet")).clicked() {
                        let mut s = lock(sh);
                        self.data_msg = Some((true, match c {
                            Confirm::Wipe => {
                                s.data.bulut.wipe_current();
                                tr!("Buluttaki veriler birkaç saniye içinde silinecek.").into()
                            }
                            Confirm::Renew => {
                                s.data.bulut.renew_school();
                                s.push_bundles();
                                s.log(tr!("📱 Okul kimliği yenilendi"));
                                tr!("Okul kimliği yenilendi. Yeni bağlantı QR kodunu telefonlara okutun.").into()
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
            status_line(ui, &self.data_msg);
            if let Some(e) = bulut::status().wipe_error {
                ui.colored_label(Color32::from_rgb(190, 40, 40), tr!("Eski veriler silinemedi, yeniden denenecek: {hata}", hata = e));
            } else if waiting {
                ui.weak(tr!("Siliniyor…"));
            }
        });
    }
}

impl WebForm {
    fn load(cfg: &BulutConfig) -> WebForm {
        WebForm { key: web_yayin::load_key(), site: cfg.web_site.clone(), ..Default::default() }
    }

    /// `job` arka planda çalışır; gönderdiği olayları `poll` işler.
    fn start(&mut self, ctx: &egui::Context, text: &str, job: impl FnOnce(&dyn Fn(WebEvent)) + Send + 'static) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            job(&|e| {
                let _ = tx.send(e);
                ctx.request_repaint();
            })
        });
        self.busy = Some((text.into(), rx));
        self.msg = None;
    }

    fn find_sites(&mut self, ctx: &egui::Context) {
        if let Some(k) = self.key.clone() {
            self.start(ctx, tr!("Siteler alınıyor…"), move |send| send(WebEvent::Sites(web_yayin::list_sites(&k))));
        }
    }

    fn poll(&mut self, sh: &SharedRef) {
        let Some((text, rx)) = &mut self.busy else { return };
        let done = loop {
            match rx.try_recv() {
                Ok(WebEvent::Progress(p)) => *text = p,
                Ok(e) => break Some(e),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => break None,
            }
        };
        self.busy = None;
        self.msg = Some(match done {
            Some(WebEvent::Sites(Ok(sites))) => {
                if !sites.contains(&self.site) {
                    // Birden çok site varsa hangisinin değişeceğini kullanıcı seçer.
                    self.site = if sites.len() == 1 { sites[0].clone() } else { String::new() };
                }
                self.sites = sites;
                (true, tr!("Anahtar geçerli. Siteyi seçip yayınlayabilirsiniz.").into())
            }
            Some(WebEvent::Published(site, Ok(()))) => {
                let mut s = lock(sh);
                s.data.bulut.web_site = site;
                s.data.bulut.web_version = VERSION.into();
                s.save();
                let url = format!("https://{}", s.data.bulut.web_address());
                s.log(tr!("📱 Web uygulaması yayınlandı: {adres}", adres = url));
                (true, tr!("Web uygulaması yayınlandı: {adres}", adres = url))
            }
            Some(WebEvent::Sites(Err(e)) | WebEvent::Published(_, Err(e))) => (false, e),
            _ => (false, tr!("İşlem beklenmedik şekilde durdu.").into()),
        });
    }

    fn take_key(&mut self, ctx: &egui::Context, text: &str) {
        match ServiceKey::parse(text).and_then(|k| web_yayin::save_key(&k).map(|()| k)) {
            Ok(k) => {
                self.key = Some(k);
                self.sites.clear();
                self.find_sites(ctx);
            }
            Err(e) => self.msg = Some((false, e)),
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        self.poll(sh);
        section(ui, tr!("Web uygulamasını kendi adresinizde yayınlama (isteğe bağlı)"), |ui| {
            let (address, published) = {
                let s = lock(sh);
                (s.data.bulut.web_address(), s.data.bulut.web_version.clone())
            };
            ui.horizontal(|ui| {
                ui.label(tr!("Web uygulamasının adresi:"));
                ui.hyperlink_to(&address, format!("https://{address}"));
                if !published.is_empty() {
                    ui.weak(format!("v{published}"));
                }
            });
            if !published.is_empty() && published != VERSION {
                ui.colored_label(
                    Color32::from_rgb(190, 110, 20),
                    tr!("Sitenizde v{eski} yayında; v{yeni} için yeniden yayınlayın.", eski = published, yeni = VERSION),
                );
            }
            match self.key.clone() {
                None => self.key_entry(ui),
                Some(k) => self.publish_form(ui, &k),
            }
            if let Some((text, _)) = &self.busy {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(text);
                });
            }
            status_line(ui, &self.msg);
        });
    }

    fn key_entry(&mut self, ui: &mut egui::Ui) {
        ui.weak(tr!(
            "Kendi Firebase projenizin hizmet hesabı anahtarı gerekir: konsolda Hosting'i açın, sonra Proje ayarları → \
             Hizmet hesapları → \"Yeni özel anahtar oluştur\" ile JSON dosyasını indirip buraya verin. Anahtar yalnızca bu \
             bilgisayarda saklanır; öğrenci bilgisayarlarına ve telefonlara gönderilmez. Dosyayı kimseyle paylaşmayın."
        ));
        ui.horizontal(|ui| {
            if ui.button(tr!("🌐 Firebase konsolunu aç")).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab("https://console.firebase.google.com/"));
            }
            if ui.button(tr!("📂 Anahtar dosyasını seç…")).clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file() {
                    match std::fs::read_to_string(p) {
                        Ok(t) => self.take_key(ui.ctx(), &t),
                        Err(e) => self.msg = Some((false, tr!("Dosya okunamadı: {hata}", hata = e))),
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label(tr!("ya da içeriğini yapıştırın:"));
            ui.add(egui::TextEdit::singleline(&mut self.pasted).password(true).desired_width(260.0));
            if ui.add_enabled(!self.pasted.trim().is_empty(), egui::Button::new(tr!("💾 Kaydet"))).clicked() {
                let t = std::mem::take(&mut self.pasted);
                self.take_key(ui.ctx(), &t);
            }
        });
    }

    fn publish_form(&mut self, ui: &mut egui::Ui, key: &ServiceKey) {
        let idle = self.busy.is_none();
        ui.label(tr!("Kayıtlı anahtar: {hesap} (proje: {proje})", hesap = key.client_email, proje = key.project_id));
        ui.add_enabled_ui(idle, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr!("Site:"));
                let before = self.site.clone();
                let shown = if before.is_empty() { tr!("seçin").to_string() } else { format!("{before}.web.app") };
                egui::ComboBox::from_id_salt("web_site").selected_text(shown).width(260.0).show_ui(ui, |ui| {
                    for s in &self.sites {
                        ui.selectable_value(&mut self.site, s.clone(), format!("{s}.web.app"));
                    }
                });
                if self.site != before {
                    self.confirm = false;
                }
                if ui.button(tr!("🔄 Siteleri getir")).clicked() {
                    self.find_sites(ui.ctx());
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.site.is_empty(), egui::Button::new(tr!("🌐 Web uygulamasını yayınla"))).clicked() {
                    self.confirm = true;
                }
                if ui.button(tr!("🗑 Anahtarı bu bilgisayardan sil")).clicked() {
                    self.msg = Some(match web_yayin::delete_key() {
                        Ok(()) => {
                            self.key = None;
                            self.sites.clear();
                            self.confirm = false;
                            (true, tr!("Anahtar silindi. Yayınlanmış site çalışmaya devam eder; anahtarı konsoldan da silebilirsiniz.").into())
                        }
                        Err(e) => (false, e),
                    });
                }
            });
        });
        if self.confirm && idle {
            ui.colored_label(
                Color32::from_rgb(190, 110, 20),
                tr!("{site}.web.app adresindeki içeriğin tamamı KilitX Mobil v{surum} ile değiştirilsin mi?", site = self.site, surum = VERSION),
            );
            ui.horizontal(|ui| {
                if ui.button(tr!("Evet")).clicked() {
                    self.confirm = false;
                    let (key, site) = (key.clone(), self.site.clone());
                    self.start(ui.ctx(), tr!("Hazırlanıyor…"), move |send| {
                        let res = web_yayin::publish(&key, &site, &|p| send(WebEvent::Progress(p)));
                        send(WebEvent::Published(site, res));
                    });
                }
                if ui.button(tr!("Vazgeç")).clicked() {
                    self.confirm = false;
                }
            });
        }
    }
}

/// Köprüyü açma / kapama, durum ve telefonlara anahtar ekleme.
fn bridge(ui: &mut egui::Ui, sh: &SharedRef) {
    section(ui, tr!("Telefondan kilit açma ve yönetim"), |ui| {
        let (mut on, no_db, address) = {
            let s = lock(sh);
            (s.data.bulut.enabled, s.data.bulut.db.is_empty(), s.data.bulut.web_address())
        };
        // Veritabanı bağlı değilken yalnızca kapatılabilir.
        let usable = !no_db || on;
        let bridge_box = egui::Checkbox::new(&mut on, RichText::new(tr!("Mobil bulut köprüsü açık")).strong());
        if ui.add_enabled(usable, bridge_box).changed() {
            let mut s = lock(sh);
            s.data.bulut.enabled = on;
            s.data.bulut.ensure_ids();
            s.save();
            // Bilgisayarlar okul kimliğini ve ortak anahtarı paketle alır.
            s.push_bundles();
            s.log(if on { tr!("📱 Mobil bulut köprüsü açıldı") } else { tr!("📱 Mobil bulut köprüsü kapatıldı") });
        }
        ui.label(tr!(
            "Açıkken öğretmenler KilitX Mobil uygulamasından (telefon ya da {adres}) istedikleri sınıfın \
             kilidini internet üzerinden açar veya kilitler. Yönetici anahtarı olanlar ayrıca mesaj, zil, kapatma, \
             uyandırma, duyuru, bildirim, kilit ekranı resmi / videosu gönderir ve buradaki ayarları değiştirir.",
            adres = address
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
        let (enabled, no_db) = {
            let s = lock(sh);
            (s.data.bulut.enabled, s.data.bulut.db.is_empty())
        };
        if no_db {
            ui.colored_label(Color32::from_rgb(190, 110, 20), tr!("Köprü çalışmıyor: okulun Firebase veritabanı bağlı değil."));
        } else if !enabled {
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
