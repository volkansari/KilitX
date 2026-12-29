use std::path::{Path, PathBuf};

use kilitx_common::crypto::random_token;
use kilitx_common::kurulum::load_kurulum;
use kilitx_common::models::{ClientBundle, Settings};
use kilitx_common::util::{data_dir, load_json, save_json};
use serde::{Deserialize, Serialize};

use crate::servis::Machine;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClientConfig {
    /// Bu bilgisayarın kalıcı kimliği (servis varsa tüm kullanıcı hesaplarında aynıdır, bkz. `servis::Machine`)
    pub id: String,
    /// Uygulanmış son kurulum adının kimliği
    pub setup_id: String,
    /// Bu hesabın ortak kimliğe geçmeden önceki kimliği
    pub old_id: String,
    /// Sunucu adresi; boşsa ağda otomatik aranır
    pub server: String,
    /// Ağda en son bulunan yönetim paneli adresi (`server` boşken önce buna sorulur)
    pub last_server: String,
    pub group: String,
    /// Yönetim panelinden verilen ad (boş: sistemin bilgisayar adı kullanılır)
    pub name: String,
    /// Sunucudan alınan son yapılandırma (sunucuya ulaşılamazsa kullanılır)
    pub bundle: Option<ClientBundle>,
    pub shown_notifications: Vec<u64>,
    /// Telefondan gönderilip indirilmiş dosyaların kayıt kimlikleri (bir dosya bir kez indirilir)
    pub cloud_files: Vec<String>,
    /// Uzaktan güncelleme öncesindeki kilit durumu: yeni sürüm açılınca bir kez uygulanır.
    pub resume_locked: Option<bool>,
    /// Kilidi açan: program yeniden başlayınca panelde ad kaybolmasın. Kilitlenince silinir.
    pub unlocked: Option<Unlocked>,
}

/// Kilidi kim, ne zaman açtı ve bilgisayar ne zaman başlatılmıştı (Unix sn).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Unlocked {
    pub by: String,
    pub at: u64,
    pub boot: u64,
}

impl Unlocked {
    pub fn now(by: String) -> Self {
        Self { by, at: kilitx_common::totp::unix_now().max(0) as u64, boot: sysinfo::System::boot_time() }
    }

    /// Bilgisayar o zamandan beri kapatılmadı mı? Açılış zamanı saatten hesaplandığı için (saat eşitlemesi)
    /// birkaç dakikalık fark kabul edilir. Windows hızlı başlatmada kapanış açılış zamanını değiştirmez:
    /// dünkü ad bugün görünmesin diye kayıt en fazla 12 saat geçerlidir.
    pub fn still(&self, now: &Unlocked) -> bool {
        self.boot.abs_diff(now.boot) <= 180 && now.at.abs_diff(self.at) <= 12 * 3600
    }
}

impl ClientConfig {
    pub fn path() -> PathBuf {
        data_dir().join("istemci.json")
    }

    pub fn load() -> Self {
        let mut c = Self::read(&Self::path());
        if let Some(b) = &mut c.bundle {
            b.drop_shared_cloud();
        }
        if c.id.is_empty() {
            c.id = random_token(8);
            c.save();
        }
        // Kurulum programının bıraktığı makine geneli ayarlar (yalnızca yönetici yazabilir).
        // Sunucu adresi kurulumda verildiyse her zaman o kullanılır; grup yalnızca boşsa
        // doldurulur, çünkü öğretmenin panelden atadığı grup kullanıcı yapılandırmasında saklanır.
        if let Some(k) = load_kurulum() {
            if !k.server.trim().is_empty() {
                c.server = k.server.trim().to_string();
            }
            if c.group.trim().is_empty() && !k.group.trim().is_empty() {
                c.group = k.group.trim().to_string();
            }
        }
        c
    }

    /// Dosya bozuksa ya da silinmişse yedeği okunur: ayarlar, ders saatleri ve bilgisayarın kimliği
    /// yönetime bağlanmadan da korunur.
    fn read(path: &Path) -> Self {
        load_json(path).or_else(|| load_json(&backup_path(path))).unwrap_or_default()
    }

    fn write(&self, path: &Path) -> std::io::Result<()> {
        save_json(path, self)?;
        save_json(&backup_path(path), self)
    }

    pub fn save(&self) {
        if let Err(e) = self.write(&Self::path()) {
            eprintln!("Yapılandırma kaydedilemedi: {e}");
        }
    }

    pub fn machine(&self) -> Machine {
        Machine { id: self.id.clone(), name: self.name.clone(), group: self.group.clone(), setup_id: self.setup_id.clone() }
    }

    /// Bilgisayarın ortak kaydını bu hesaba uygular. Dönen: kimlik değişti mi?
    pub fn adopt(&mut self, m: &Machine) -> bool {
        let changed = self.id != m.id;
        if changed {
            self.old_id = std::mem::replace(&mut self.id, m.id.clone());
        }
        self.name = m.name.clone();
        self.group = m.group.clone();
        self.setup_id = m.setup_id.clone();
        changed
    }

    pub fn settings(&self) -> Settings {
        self.bundle.as_ref().map(|b| b.settings.clone()).unwrap_or_default()
    }

    /// İstemci başlarken ekran kilitlensin mi? Uzaktan güncellemeden sonra önceki durum (`resume`) sürer;
    /// panelden henüz ayar gelmediyse kilitli başlar.
    pub fn starts_locked(&self, resume: Option<bool>) -> bool {
        resume.unwrap_or_else(|| self.settings().lock_on_start)
    }
}

fn backup_path(path: &Path) -> PathBuf {
    path.with_extension("yedek.json")
}

#[cfg(test)]
mod tests {
    use super::*;
    use kilitx_common::models::Lesson;

    #[test]
    fn unlocker_survives_only_a_client_restart() {
        let u = |at, boot| Unlocked { by: "Ali (mobil kod)".into(), at, boot };
        let saved = u(100_000, 90_000);
        assert!(saved.still(&u(101_000, 90_002)));
        assert!(!saved.still(&u(101_000, 100_900)), "bilgisayar yeniden başlatıldı");
        assert!(!saved.still(&u(100_000 + 17 * 3600, 90_000)), "hızlı başlatma: ertesi gün");
        // Eski ayar dosyasında alan yoktur.
        assert!(serde_json::from_str::<ClientConfig>("{}").unwrap().unlocked.is_none());
    }

    #[test]
    fn accounts_share_the_computer() {
        let m = Machine { id: "pc1".into(), name: "Tahta 10-A".into(), group: "10-A".into(), setup_id: "k1".into() };
        let mut c = ClientConfig { id: "hesap2".into(), group: "eski".into(), ..Default::default() };
        assert!(c.adopt(&m));
        assert_eq!((c.machine(), c.old_id.as_str()), (m.clone(), "hesap2"));
        // Yeniden uygulanınca eski kimlik korunur.
        assert!(!c.adopt(&m));
        assert_eq!(c.old_id, "hesap2");
    }

    #[test]
    fn starts_locked_unless_panel_says_otherwise() {
        let mut c = ClientConfig::default();
        assert!(c.starts_locked(None), "varsayılan kilitli");
        let mut b = ClientBundle::default();
        b.settings.lock_on_start = false;
        c.bundle = Some(b);
        assert!(!c.starts_locked(None));
        assert!(c.starts_locked(Some(true)), "güncellemeden önce kilitliydi");
    }

    #[test]
    fn settings_survive_without_panel() {
        let dir = std::env::temp_dir().join(format!("kilitx-ayar-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("istemci.json");
        let mut b = ClientBundle { lessons: vec![Lesson::new(470, 505)], ..Default::default() };
        b.settings.lock_at_lesson_end = true;
        let c = ClientConfig { id: "pc1".into(), bundle: Some(b), ..Default::default() };
        c.write(&path).unwrap();
        let check = || {
            let r = ClientConfig::read(&path);
            assert_eq!(r.id, "pc1");
            assert!(r.settings().lock_at_lesson_end);
            assert_eq!(r.bundle.unwrap().lessons, vec![Lesson::new(470, 505)]);
        };
        check();
        // Elektrik kesintisinde yarım kalmış, sonra silinmiş dosya
        std::fs::write(&path, "{\"id\": \"pc").unwrap();
        check();
        std::fs::remove_file(&path).unwrap();
        check();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
