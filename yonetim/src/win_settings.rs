use eframe::egui::{self, vec2, Align, Align2, Color32, FontId, Layout, RichText, Sense};
use kilitx_common::crypto::random_token;
use kilitx_common::models::{IdleAction, Settings};
use kilitx_common::{tr, CLIENT_FILE_PORT, DISCOVERY_PORT, SERVER_FILE_PORT, SERVER_PORT};

use crate::state::{lock, SharedRef};
use crate::widgets::{dialog, section, status_line, tab_bar};

#[derive(Default)]
pub struct SettingsWin {
    pub open: bool,
    tab: usize,
    s: Settings,
    groups: Vec<String>,
    new_proc: String,
    new_group: String,
    show_secret: bool,
    pub password: crate::win_login::PasswordForm,
    msg: Option<(bool, String)>,
}

/// "📱 Mobil" sekmesi: telefondan kilit açma ve yönetim (Firebase bulut köprüsü).
fn mobile_cloud(ui: &mut egui::Ui, sh: &SharedRef) {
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
    section(ui, tr!("Telefonlara anahtar ekleme"), |ui| {
        ui.label(tr!(
            "🔑 Anahtarlar penceresinde öğretmen ya da yönetici mobil anahtarı oluşturun ve \"QR kodu göster\" ile \
             telefona okutun. Bu sürümden önce eklenen anahtarlarda QR kodu bir kez yeniden okutulmalıdır \
             (eski QR kodunda okul kimliği yoktur; 5 haneli kod yine çalışır)."
        ));
    });
}

impl SettingsWin {
    pub fn open_win(&mut self, sh: &SharedRef) {
        let s = lock(sh);
        self.s = s.data.settings.clone();
        self.groups = s.data.groups.clone();
        self.msg = None;
        self.open = true;
    }

    pub fn show(&mut self, ctx: &egui::Context, sh: &SharedRef) {
        if !self.open {
            return;
        }
        let mut open = self.open;
        dialog(ctx, tr!("Ayarlar"), &mut open, [660.0, 640.0]).show(ctx, |ui| {
            tab_bar(ui, &mut self.tab, &[tr!("⚙ Genel"), tr!("🔒 Kilit Ekranı"), tr!("⛔ Engellenenler"), tr!("👥 Gruplar"), tr!("🌐 Ağ"), tr!("📱 Mobil"), tr!("🔐 Panel")]);
            egui::ScrollArea::vertical().max_height(500.0).show(ui, |ui| match self.tab {
                0 => self.general(ui, sh),
                1 => self.lock_screen(ui),
                2 => self.blocked(ui),
                3 => self.groups_tab(ui),
                4 => self.network(ui, sh),
                5 => mobile_cloud(ui, sh),
                _ => self.password.ui(ui, sh, &mut self.msg),
            });
            status_line(ui, &self.msg);
            ui.separator();
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr!("💾 Kaydet")).clicked() {
                    let mut s = lock(sh);
                    self.s.user_folder = kilitx_common::util::clean_folder_name(&self.s.user_folder);
                    s.data.settings = self.s.clone();
                    kilitx_common::i18n::set_language(&self.s.dil);
                    s.data.groups = self.groups.clone();
                    s.save();
                    s.push_bundles();
                    s.log(tr!("Ayarlar güncellendi ve bilgisayarlara gönderildi"));
                    self.msg = Some((true, tr!("Kaydedildi ve tüm bilgisayarlara gönderildi.").into()));
                }
                if ui.button(tr!("Varsayılan")).clicked() {
                    self.s = Settings::default();
                    self.msg = Some((true, tr!("Varsayılan değerler yüklendi (kaydetmeyi unutmayın).").into()));
                }
            });
        });
        self.open = open && self.open;
    }

    fn general(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        section(ui, tr!("Dil"), |ui| {
            let langs = kilitx_common::i18n::languages();
            let auto = tr!("Otomatik (işletim sisteminin dili)");
            let current = langs.iter().find(|(c, _)| *c == self.s.dil).map(|(_, n)| *n).unwrap_or(auto);
            let before = self.s.dil.clone();
            egui::ComboBox::from_id_salt("dil").selected_text(current).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.s.dil, String::new(), auto);
                for (code, name) in &langs {
                    ui.selectable_value(&mut self.s.dil, code.to_string(), *name);
                }
            });
            // Dil seçimi beklemeden uygulanır ve kaydedilir; diğer ayarlar "Kaydet"i bekler.
            if self.s.dil != before {
                kilitx_common::i18n::set_language(&self.s.dil);
                let mut s = lock(sh);
                s.data.settings.dil = self.s.dil.clone();
                s.save();
                s.push_bundles();
                s.log(tr!("Arayüz dili değiştirildi ve bilgisayarlara gönderildi"));
            }
            ui.label(tr!(
                "Panel ve öğrenci bilgisayarlarının (kilit ekranı, bildirimler) arayüz dili. Seçince hemen uygulanır."
            ));
        });
        section(ui, tr!("Otomatik Kapanma"), |ui| {
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut self.s.idle_minutes).range(1..=600));
                ui.label(tr!("dakikada anahtar kullanılmazsa bilgisayar"));
                egui::ComboBox::from_id_salt("idle_action")
                    .selected_text(match self.s.idle_action {
                        IdleAction::KeepRunning => tr!("çalışmaya devam etsin."),
                        IdleAction::Shutdown => tr!("kapansın."),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.s.idle_action, IdleAction::KeepRunning, tr!("çalışmaya devam etsin."));
                        ui.selectable_value(&mut self.s.idle_action, IdleAction::Shutdown, tr!("kapansın."));
                    });
            });
            for (i, t) in self.s.shutdown_times.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    ui.push_id(i, |ui| {
                        ui.checkbox(&mut t.enabled, tr!("Bilgisayar saat"));
                        ui.add_enabled_ui(t.enabled, |ui| {
                            ui.add(egui::DragValue::new(&mut t.hour).range(0..=23).custom_formatter(|n, _| format!("{:02}", n as i64)));
                            ui.add(egui::DragValue::new(&mut t.minute).range(0..=59).custom_formatter(|n, _| format!("{:02}", n as i64)));
                            ui.label(tr!("'da kapansın."));
                        });
                    });
                });
            }
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.s.shutdown_after_last_lesson, tr!("Günün son dersi bitince"));
                ui.add_enabled_ui(self.s.shutdown_after_last_lesson, |ui| {
                    ui.add(egui::DragValue::new(&mut self.s.last_lesson_shutdown_delay).range(0..=120));
                    ui.label(tr!("dakika sonra kapansın."));
                });
            });
            let last = lock(sh).data.lessons.iter().map(|l| l.end_min).max();
            ui.weak(match last {
                Some(m) => tr!(
                    "Son ders {saat}'da bitiyor (ders programından). Bilgisayarlar bunu yönetim bağlantısı olmadan da uygular.",
                    saat = format!("{:02}:{:02}", m / 60, m % 60)
                ),
                None => tr!("Ders programı boş; son ders saati ders programından alınır.").to_string(),
            });
            ui.weak(tr!("Zamanlanmış kapanmada öğrencilere 1 dakika önceden uyarı gösterilir."));
        });
        section(ui, tr!("Kilitleme"), |ui| {
            ui.checkbox(&mut self.s.lock_on_start, tr!("Bilgisayar açıldığında kilitli başlasın"));
            ui.checkbox(&mut self.s.lock_at_lesson_end, tr!("Her ders bitiminde (teneffüste) otomatik kilitlensin"));
            ui.checkbox(&mut self.s.lock_on_usb_removal, tr!("USB anahtarla açılan bilgisayar, USB çıkarılınca tekrar kilitlensin"));
            ui.checkbox(&mut self.s.disable_task_manager, tr!("Kilitliyken Görev Yöneticisi engellensin (Windows)"));
        });
        section(ui, tr!("Ders Zili ve Sayaç"), |ui| {
            ui.checkbox(&mut self.s.bell_at_lesson_end, tr!("Ders bitiminde öğrenci bilgisayarlarında zil çalsın"));
            ui.checkbox(&mut self.s.bell_at_lesson_start, tr!("Ders başlangıcında da zil çalsın"));
            ui.checkbox(
                &mut self.s.show_lesson_timer,
                tr!("Kilit açıkken ekranın köşesinde dersin bitimine kalan süre gösterilsin"),
            );
            ui.weak(tr!("Saatler, ana penceredeki ders programından alınır. Kilit ekranında da kalan süre gösterilir."));
            ui.horizontal(|ui| {
                if ui.button(tr!("▶ Bu bilgisayarda dinle")).clicked() {
                    kilitx_common::bell::play();
                }
                if ui.button(tr!("🔔 Tüm öğrenci bilgisayarlarında şimdi çal")).clicked() {
                    let mut s = lock(sh);
                    let ids: Vec<String> = s.clients.keys().cloned().collect();
                    let n = s.send_to(&ids, kilitx_common::protocol::ToClient::Bell);
                    s.log(tr!("🔔 Zil {n} bilgisayarda çalındı", n = n));
                    self.msg = Some((true, tr!("Zil {n} bilgisayarda çalındı.", n = n)));
                }
            });
        });
        section(ui, tr!("Öğrenci Bilgisayarındaki Klasör"), |ui| {
            ui.horizontal(|ui| {
                ui.label(tr!("Klasör adı:"));
                ui.add(egui::TextEdit::singleline(&mut self.s.user_folder).char_limit(60).hint_text(kilitx_common::util::DEFAULT_USER_FOLDER));
            });
            ui.weak(tr!(
                "Gönderilen dosyalar kullanıcının ev dizinindeki bu klasöre kaydedilir: \"Gelen\" (dosya transferi) ve \
                 \"Drive\" (sınıf klasörleri). Ad değişince var olan dosyalar yeni klasöre taşınır."
            ));
        });
    }

    fn lock_screen(&mut self, ui: &mut egui::Ui) {
        section(ui, tr!("Kilit ekranı mesajı"), |ui| {
            ui.add(egui::TextEdit::multiline(&mut self.s.lock_message).desired_rows(3).desired_width(f32::INFINITY));
        });
        section(ui, tr!("Görünüm"), |ui| {
            ui.horizontal(|ui| {
                ui.label(tr!("Arka plan rengi:"));
                ui.color_edit_button_srgb(&mut self.s.lock_bg);
            });
            ui.checkbox(&mut self.s.show_clock, tr!("Saat ve tarih gösterilsin"));
            ui.checkbox(&mut self.s.show_lesson_status, tr!("Ders durumu gösterilsin (kaçıncı ders / teneffüs)"));
            ui.checkbox(&mut self.s.show_announcements, tr!("Duyurular gösterilsin"));
        });
        ui.label(tr!("Önizleme:"));
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().min(560.0), 170.0), Sense::hover());
        let [r, g, b] = self.s.lock_bg;
        let p = ui.painter();
        p.rect_filled(rect, 6.0, Color32::from_rgb(r, g, b));
        if self.s.show_clock {
            p.text(rect.center_top() + vec2(0.0, 36.0), Align2::CENTER_CENTER, "10:45", FontId::proportional(36.0), Color32::WHITE);
        }
        p.text(rect.center() + vec2(0.0, 6.0), Align2::CENTER_CENTER, tr!("🔒 Bu bilgisayar kilitli"), FontId::proportional(18.0), Color32::WHITE);
        let msg: String = self.s.lock_message.chars().take(80).collect();
        p.text(rect.center() + vec2(0.0, 34.0), Align2::CENTER_CENTER, msg, FontId::proportional(12.0), Color32::from_gray(220));
        p.rect_filled(
            egui::Rect::from_center_size(rect.center_bottom() - vec2(0.0, 26.0), vec2(200.0, 24.0)),
            4.0,
            Color32::from_white_alpha(230),
        );
    }

    fn blocked(&mut self, ui: &mut egui::Ui) {
        section(ui, tr!("Engellenen programlar"), |ui| {
            ui.weak(tr!("Listeye eklenen programlar öğrenci bilgisayarlarında birkaç saniyede bir kontrol edilip kapatılır."));
            ui.horizontal(|ui| {
                let r = ui.add(egui::TextEdit::singleline(&mut self.new_proc).hint_text(tr!("ör: steam.exe veya chrome")).desired_width(260.0));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if (ui.button(tr!("➕ Ekle")).clicked() || enter) && !self.new_proc.trim().is_empty() {
                    let p = self.new_proc.trim().to_string();
                    if !self.s.blocked_processes.iter().any(|x| x.eq_ignore_ascii_case(&p)) {
                        self.s.blocked_processes.push(p);
                    }
                    self.new_proc.clear();
                }
            });
            ui.add_space(4.0);
            let mut remove = None;
            if self.s.blocked_processes.is_empty() {
                ui.weak(tr!("Engellenen program yok."));
            }
            for (i, p) in self.s.blocked_processes.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button("✖").clicked() {
                        remove = Some(i);
                    }
                    ui.label(p);
                });
            }
            if let Some(i) = remove {
                self.s.blocked_processes.remove(i);
            }
        });
    }

    fn groups_tab(&mut self, ui: &mut egui::Ui) {
        section(ui, tr!("Sınıflar / Gruplar"), |ui| {
            ui.weak(tr!("Gruplar; duyuru, bildirim ve komut hedeflemede kullanılır. Bir bilgisayarı gruba atamak için kartına sağ tıklayın → Grup Ata."));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.new_group).hint_text(tr!("ör: 9-A, Bilişim Lab 1")).desired_width(240.0));
                if ui.button(tr!("➕ Ekle")).clicked() && !self.new_group.trim().is_empty() {
                    let g = self.new_group.trim().to_string();
                    if !self.groups.contains(&g) {
                        self.groups.push(g);
                        self.groups.sort();
                    }
                    self.new_group.clear();
                }
            });
            let mut remove = None;
            for (i, g) in self.groups.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.small_button("✖").clicked() {
                        remove = Some(i);
                    }
                    ui.label(g);
                });
            }
            if let Some(i) = remove {
                self.groups.remove(i);
            }
        });
    }

    fn network(&mut self, ui: &mut egui::Ui, sh: &SharedRef) {
        let (secret, path) = {
            let s = lock(sh);
            (s.data.lab_secret.clone(), s.data_path().display().to_string())
        };
        section(ui, tr!("Sunucu Adresi"), |ui| {
            let ip = kilitx_common::net::local_ip().map(|i| i.to_string()).unwrap_or_else(|| tr!("bilinmiyor").into());
            ui.label(tr!("Bu bilgisayarın IP adresi: {ip}", ip = ip));
            ui.weak(tr!("İstemciler sunucuyu ağda otomatik bulur. Farklı bir alt ağdaysalar istemciyi şu şekilde başlatın:"));
            ui.monospace(format!("lab-istemci --sunucu {ip}"));
        });
        section(ui, tr!("Kullanılan portlar (güvenlik duvarında izin verin)"), |ui| {
            egui::Grid::new("ports").num_columns(2).show(ui, |ui| {
                ui.label(format!("TCP {SERVER_PORT}"));
                ui.label(tr!("İstemci bağlantıları (yönetim bilgisayarı)"));
                ui.end_row();
                ui.label(format!("UDP {DISCOVERY_PORT}"));
                ui.label(tr!("Sunucu keşfi (yönetim bilgisayarı)"));
                ui.end_row();
                ui.label(format!("TCP {SERVER_FILE_PORT}"));
                ui.label(tr!("Medya, Drive ve güncelleme dosyaları (yönetim bilgisayarı)"));
                ui.end_row();
                ui.label(format!("TCP {CLIENT_FILE_PORT}"));
                ui.label(tr!("Dosya alma (öğrenci bilgisayarları)"));
                ui.end_row();
            });
        });
        section(ui, tr!("Laboratuvar anahtarı"), |ui| {
            ui.weak(tr!("Dosya transferlerini yetkilendirmek için kullanılan ortak gizli anahtar. Bilgisayarlara otomatik dağıtılır."));
            ui.horizontal(|ui| {
                if self.show_secret {
                    ui.monospace(&secret);
                } else {
                    ui.monospace("••••••••••••••••");
                }
                ui.checkbox(&mut self.show_secret, tr!("Göster"));
                if ui.button(tr!("Yeni anahtar üret")).clicked() {
                    let mut s = lock(sh);
                    s.data.lab_secret = random_token(16);
                    s.save();
                    s.push_bundles();
                    self.msg = Some((true, tr!("Yeni laboratuvar anahtarı üretildi ve dağıtıldı.").into()));
                }
            });
        });
        ui.label(RichText::new(tr!("Veri dosyası: {dosya}", dosya = path)).weak());
    }
}
