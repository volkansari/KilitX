//! Grafik arayüz olmadan (sunucu/SSH üzerinden) yönetim için basit konsol modu.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use chrono::Local;
use kilitx_common::models::{KeyEntry, KeyKind, PowerAction};
use kilitx_common::protocol::ToClient;
use kilitx_common::i18n::t;
use kilitx_common::{totp, tr, tr_noop};

use crate::state::{lock, Shared, SharedRef};

/// Komut adları (liste, kilitle, ...) çevrilmemelidir: konsol bunları olduğu gibi bekler.
const HELP: &str = tr_noop!("Komutlar:
  liste                         bilgisayarları listele
  kilitle [hepsi|ad]            kilitle
  ac [hepsi|ad]                 kilidi aç
  zil [hepsi|ad]                zili şimdi çal
  mesaj <metin>                 tüm çevrimiçi bilgisayarlara mesaj
  dosya <yol>                   dosyayı tüm çevrimiçi bilgisayarlara gönder
  calistir <komut>              tüm çevrimiçi bilgisayarlarda program aç
  kapat|yenidenbaslat [hepsi|ad]
  uyandir [hepsi|ad]            kapalı bilgisayarları Wake on LAN / WLAN ile aç
  grup <ad> <grup>              bilgisayarı gruba ata
  mobil <öğretmen>              mobil anahtar (5 haneli kod) oluştur
  yonetici <ad>                 yönetici mobil anahtarı oluştur (telefondan yönetim)
  anahtarlar                    kayıtlı anahtarlar
  yardim | cikis");

fn targets(s: &Shared, arg: &str) -> Vec<String> {
    let arg = arg.trim();
    s.clients
        .values()
        .filter(|c| c.online && (arg.is_empty() || arg == "hepsi" || c.hostname.eq_ignore_ascii_case(arg) || c.id == arg))
        .map(|c| c.id.clone())
        .collect()
}

pub fn run(sh: SharedRef) {
    println!("{}\n{}", tr!("KilitX Yönetim — konsol modu"), t(HELP));
    let stdin = io::stdin();
    print!("> ");
    let _ = io::stdout().flush();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim();
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        let mut s = lock(&sh);
        match cmd {
            "" => {}
            "liste" => {
                if s.clients.is_empty() {
                    println!("{}", tr!("(bilgisayar yok)"));
                }
                for c in s.clients.values() {
                    println!(
                        "{:<20} {:<15} {:<10} {:<11} {}",
                        c.hostname,
                        c.ip,
                        if c.group.is_empty() { "-" } else { &c.group },
                        if !c.online { tr!("çevrimdışı") } else if c.locked { tr!("KİLİTLİ") } else { tr!("açık") },
                        c.unlocked_by.clone().unwrap_or_default()
                    );
                }
            }
            "kilitle" => println!("{}", tr!("{n} bilgisayar kilitleniyor", n = s.send_to(&targets(&s, rest), ToClient::Lock))),
            "ac" => println!("{}", tr!("{n} bilgisayarın kilidi açılıyor", n = s.send_to(&targets(&s, rest), ToClient::Unlock))),
            "zil" => println!("{}", tr!("{n} bilgisayarda zil çalıyor", n = s.send_to(&targets(&s, rest), ToClient::Bell))),
            "mesaj" => println!(
                "{}",
                tr!(
                    "{n} bilgisayara gönderildi",
                    n = s.send_to(&targets(&s, ""), ToClient::Message { title: tr!("Öğretmen Mesajı").into(), body: rest.into() })
                )
            ),
            "calistir" => println!("{}", tr!("{n} bilgisayarda çalıştırıldı", n = s.send_to(&targets(&s, ""), ToClient::Run(rest.into())))),
            "kapat" => println!("{}", tr!("{n} bilgisayar kapatılıyor", n = s.send_to(&targets(&s, rest), ToClient::Power(PowerAction::Shutdown)))),
            "yenidenbaslat" => {
                println!("{}", tr!("{n} bilgisayar yeniden başlatılıyor", n = s.send_to(&targets(&s, rest), ToClient::Power(PowerAction::Restart))))
            }
            "uyandir" => {
                let arg = rest.trim();
                let ids: Vec<String> = s
                    .clients
                    .values()
                    .filter(|c| {
                        if arg.is_empty() || arg == "hepsi" {
                            !c.online
                        } else {
                            c.hostname.eq_ignore_ascii_case(arg) || c.id == arg
                        }
                    })
                    .map(|c| c.id.clone())
                    .collect();
                println!("{}", s.wake(&ids).text());
            }
            "dosya" => {
                let ids = targets(&s, "");
                drop(s);
                let n = crate::net::send_files(&sh, ids, vec![PathBuf::from(rest)]);
                println!("{}", tr!("{n} bilgisayara gönderim başladı", n = n));
            }
            "grup" => {
                if let Some((host, group)) = rest.split_once(' ') {
                    let ids = targets(&s, host);
                    for id in &ids {
                        s.set_group(id, group);
                    }
                    s.save();
                    println!("{}", tr!("{n} bilgisayar '{grup}' grubuna atandı", n = ids.len(), grup = group));
                } else {
                    println!("{}", tr!("kullanım: grup <ad> <grup>"));
                }
            }
            "mobil" | "yonetici" if !rest.trim().is_empty() => {
                let admin = cmd == "yonetici";
                let id = s.next_id();
                let secret = totp::generate_secret();
                s.data.keys.push(KeyEntry {
                    id,
                    teacher: rest.trim().into(),
                    kind: KeyKind::Mobile { secret: secret.clone() },
                    created: Local::now().naive_local(),
                    admin,
                });
                s.save();
                s.push_bundles();
                println!("{}", tr!("Mobil anahtar: {anahtar}  (telefondaki uygulamaya girin)", anahtar = secret));
                println!("{}", tr!("QR bağlantısı: {baglanti}", baglanti = totp::key_uri(rest.trim(), &secret, s.data.bulut.cloud_ref(id, admin))));
            }
            "anahtarlar" => {
                for k in &s.data.keys {
                    println!("{:<4} {:<25} {}", k.id, k.teacher, k.kind_label());
                }
            }
            "yardim" | "help" => println!("{}", t(HELP)),
            "cikis" | "exit" => break,
            other => println!("{}", tr!("Bilinmeyen komut: {komut}  (yardim yazın)", komut = other)),
        }
        print!("> ");
        let _ = io::stdout().flush();
    }
}
