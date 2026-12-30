//! Geliştirme önizlemesi için örnek bilgisayarlar ve ayarlar (README ekran görüntüleri; bkz. [`crate::preview`]).
//! Yalnızca debug derlemede çağrılır; gerçek okul verisi ve ağ kullanılmaz.

use std::sync::{mpsc, Arc};

use chrono::Local;
use eframe::egui::ColorImage;
use kilitx_common::models::{MediaItem, MediaKind};
use kilitx_common::oynat::{OynatOge, OynatmaDurumu, OynatmaHali};
use kilitx_common::protocol::ClientInfo;
use kilitx_common::{CLIENT_FILE_PORT, VERSION};

use crate::drive::{DriveFileEntry, DriveFolder};
use crate::oynat::OynatmaDosyasi;
use crate::state::{lock, ClientConn, ClientExt, ScreenImage, SharedRef};

/// Örnek verileri yükler. `KILITX_ONIZLEME_EKRANLAR`: `;` ile ayrılmış örnek ekran resimleri.
pub fn load(sh: &SharedRef) {
    let screens: Vec<ColorImage> = std::env::var("KILITX_ONIZLEME_EKRANLAR")
        .unwrap_or_default()
        .split(';')
        .filter_map(|p| image::open(p).ok())
        .map(|i| {
            let i = i.to_rgb8();
            ColorImage::from_rgb([i.width() as usize, i.height() as usize], i.as_raw())
        })
        .collect();
    let mut s = lock(sh);
    s.data.skip_update_check = true;
    s.data.groups = vec!["9-A".into(), "10-A".into(), "10-B".into()];
    // (ad, grup, çevrimiçi, kilitli, açan, sürüm, ekran)
    let rows = [
        ("Tahta 9-A", "9-A", true, false, Some("Ayşe Yılmaz"), VERSION, 0),
        ("Tahta 10-A", "10-A", true, true, None, VERSION, 1),
        ("Tahta 10-B", "10-B", true, false, Some("Mehmet Demir"), "1.18.1", 0),
        ("Lab PC-01", "10-B", false, false, None, "", 0),
    ];
    for (i, (name, group, online, locked, by, version, screen)) in rows.into_iter().enumerate() {
        let id = format!("ornek-{i}");
        if let Some(img) = screens.get(screen).filter(|_| online) {
            let (width, height) = (img.width() as u32, img.height() as u32);
            s.screens.insert(id.clone(), ScreenImage { image: Some(Arc::new(img.clone())), width, height, seq: 1, error: None });
        }
        let otomatik = kilitx_common::otomatik_giris::Durum {
            hesaplar: vec!["ogrenci".into(), "ogretmen".into()],
            hesap: if i == 1 { String::new() } else { "ogrenci".into() },
            ..Default::default()
        };
        let akac = kilitx_common::models::YerelEklenti {
            id: "akac".into(),
            ad: "AKAC anfi".into(),
            surum: "1.0.0".into(),
            aciklama: String::new(),
            zil: true,
        };
        let info = ClientInfo { yerel_eklentiler: Some(vec![akac]), platform: "linux-x86_64-pardus23".into(), service: true, mobile_keys: 4, oynatma: true, ffmpeg: true, otomatik_giris: Some(otomatik), ..Default::default() };
        let oynatma = (online && !locked).then(|| OynatmaDurumu {
            hal: OynatmaHali::Oynuyor,
            ad: "belgesel.mp4".into(),
            konum: 83,
            sure: 1260,
            ..Default::default()
        });
        // Alıcısı hemen bırakılan kanal: komutlar hiçbir yere gitmez.
        let tx = online.then(|| mpsc::channel().0);
        s.clients.insert(
            id.clone(),
            ClientConn {
                id,
                hostname: name.into(),
                ip: format!("192.168.1.{}", 21 + i),
                os: "Pardus 23".into(),
                version: version.into(),
                group: group.into(),
                file_port: CLIENT_FILE_PORT,
                locked,
                unlocked_by: by.map(Into::into),
                online,
                tx,
                conn_no: 0,
                ext: ClientExt { info, oynatma, ..Default::default() },
            },
        );
    }
    let d = &mut s.data.drive;
    d.email = "yonetim@okul.k12.tr".into();
    d.account_name = "Okul Yönetimi".into();
    d.client_id = "ornek".into();
    d.refresh_token = "ornek".into();
    d.root_id = "ornek".into();
    d.teachers = vec!["ogretmen@okul.k12.tr".into()];
    let file = |n: &str| DriveFileEntry { name: n.into(), ..Default::default() };
    d.folders = vec![
        DriveFolder { id: "1".into(), name: "Tüm Sınıflar".into(), groups: vec![], files: vec![file("ders-programi.pdf")] },
        DriveFolder { id: "2".into(), name: "9-A".into(), groups: vec!["9-A".into()], files: vec![] },
        DriveFolder { id: "3".into(), name: "10-A".into(), groups: vec!["10-A".into()], files: vec![file("odev.docx"), file("sunum.pptx")] },
    ];
    s.drive_status.last_sync = Some(Local::now().format("%d.%m.%Y %H:%M:%S").to_string());
    let media = |id, title: &str, kind, seconds, groups: &[&str]| MediaItem {
        id,
        file: title.into(),
        title: title.into(),
        kind,
        size: 1_200_000,
        seconds,
        groups: groups.iter().map(|g| g.to_string()).collect(),
        sound: false,
        url: String::new(),
        enabled: true,
    };
    s.data.media = vec![
        media(1, "manzara.jpg", MediaKind::Image, 10, &[]),
        media(2, "okul-tanitim.mp4", MediaKind::Video, 10, &["9-A", "10-A"]),
    ];
    let play = |no, ad: &str, boyut| OynatmaDosyasi {
        oge: OynatOge { no, ad: ad.into(), boyut, etiket: String::new() },
        yol: format!("D:\\Medya\\{ad}").into(),
    };
    s.data.oynatma = vec![play(1, "istiklal-marsi.mp3", 3_400_000), play(2, "belgesel.mp4", 182_000_000)];
    let t = Local::now().format("%H:%M:%S");
    s.log.extend([
        format!("{t}  🔓 Tahta 9-A kilidi açıldı — Ayşe Yılmaz"),
        format!("{t}  🔒 Tahta 10-A kilitlendi"),
        format!("{t}  🔓 Tahta 10-B kilidi açıldı — Mehmet Demir"),
    ]);
}
