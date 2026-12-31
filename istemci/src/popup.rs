//! Bildirim / öğretmen mesajı / "dosya alındı" penceresi.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use eframe::egui::{self, pos2, vec2, Align, Align2, Color32, FontFamily, FontId, Layout, Rect, RichText, Stroke, StrokeKind};
use kilitx_common::html_view;
use kilitx_common::models::PopupSize;
use kilitx_common::tr;
use kilitx_common::util::{incoming_dir, open_path};

use crate::ipc::PopupData;

struct PopupApp {
    data: PopupData,
    /// Kapatma düğmeyle istendi (onaylı bildirimin kapanmasına izin verilir).
    closing: bool,
    /// Linux: "tam ekran" bildirim ekrana henüz sığdırılmadı ("Utility" pencereleri Cinnamon büyütmez)
    fit_pending: bool,
    /// Tam ekran mesajın monitörü kaplayıp kaplamadığına son bakılan an
    last_force: Instant,
}

/// Sınıfta uzaktan okunacak tam ekran mesaj mı? (`Komut::Mesaj` `buyuk`)
fn is_large(data: &PopupData) -> bool {
    data.kind == "message" && data.size == Some(PopupSize::Full)
}

pub fn run() {
    let mut input = String::new();
    let _ = io::stdin().read_to_string(&mut input);
    let data: PopupData = serde_json::from_str(&input).unwrap_or(PopupData {
        kind: "message".into(),
        title: "KilitX".into(),
        body: input,
        size: None,
        require_approval: false,
        secs: None,
    });

    let large = is_large(&data);
    let mut vb = egui::ViewportBuilder::default().with_title(format!("KilitX - {}", data.title)).with_icon(crate::app_icon()).with_always_on_top();
    if large {
        // Kilit ekranındaki gibi gerçek tam ekran. "Utility" türü verilmez: Cinnamon o pencereleri tam ekran yapmaz.
        vb = vb.with_fullscreen(true).with_decorations(false).with_taskbar(false);
    } else {
        vb = crate::off_taskbar(vb);
        match data.size {
            Some(size) => match size.dims() {
                Some(d) => vb = vb.with_inner_size(d),
                None => vb = vb.with_maximized(true),
            },
            None => vb = vb.with_inner_size([520.0, 340.0]),
        }
    }
    let fit_pending = !large && cfg!(target_os = "linux") && data.size.is_some_and(|s| s.dims().is_none());
    let options = eframe::NativeOptions { viewport: vb, centered: !large, ..Default::default() };
    let _ = kilitx_common::pencere::run(
        "KilitX Bildirim",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            if large {
                html_view::install_fonts(&cc.egui_ctx);
            }
            Ok(Box::new(PopupApp { data, closing: false, fit_pending, last_force: Instant::now() }))
        }),
    );
}

/// Yazıyı en fazla `size` boyunda, `max_w` genişliğe sığdırıp ortalar; alt kenarını döndürür.
fn centered(p: &egui::Painter, x: f32, y: f32, text: &str, size: f32, max_w: f32, font: FontFamily, color: Color32) -> f32 {
    let mut g = p.layout_no_wrap(text.to_string(), FontId::new(size, font.clone()), color);
    if g.size().x > max_w {
        g = p.layout_no_wrap(text.to_string(), FontId::new(size * max_w / g.size().x, font), color);
    }
    let r = Align2::CENTER_TOP.anchor_size(pos2(x, y), g.size());
    p.galley(r.min, g, color);
    r.bottom()
}

/// Mesajın gövdesi: satırlar ve varsa kutuda gösterilecek son satır ("Etiket: değer").
fn split_body(body: &str) -> (Vec<&str>, Option<(&str, &str)>) {
    let mut lines: Vec<&str> = body.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let boxed = if lines.len() > 1 { lines.last().and_then(|l| l.split_once(": ")) } else { None };
    if boxed.is_some() {
        lines.pop();
    }
    (lines, boxed)
}

/// Liste mi (ör. toplu öğrenci çağrısı: sınıf, altında en az iki öğrenci, kutuda gideceği yer)?
fn is_list(lines: &[&str], boxed: bool) -> bool {
    boxed && lines.len() >= 3
}

/// `n` ad kaç sütunda, sütun başına kaç satırda gösterilir? Adlar alt alta kalır; sınıfın arkasından okunamayacak
/// kadar küçülmesin diye 8 addan sonra ikinci, 20 addan sonra üçüncü sütun açılır.
fn list_grid(n: usize) -> (usize, usize) {
    let columns = match n {
        0..=8 => 1,
        9..=20 => 2,
        _ => 3,
    };
    (columns, n.div_ceil(columns))
}

/// Uzun adın kısası: "Ayşe Nur Işık  ·  130" -> "A. N. Işık  ·  130". Soyadı ve numara kalır.
fn short_name(line: &str) -> String {
    let (name, number) = line.split_once("  ·  ").map_or((line, None), |(a, b)| (a, Some(b)));
    let words: Vec<&str> = name.split_whitespace().collect();
    let Some((surname, given)) = words.split_last() else { return line.to_string() };
    let mut out: String = given.iter().filter_map(|w| w.chars().next()).map(|c| format!("{c}. ")).collect();
    out.push_str(surname);
    if let Some(n) = number {
        out.push_str("  ·  ");
        out.push_str(n);
    }
    out
}

/// İlk satırı başlık, kalanları alt alta, sola dayalı ve aynı büyüklükte adlar olarak `area` içine çizer.
/// Sütuna sığmayan ad kısaltılır ([`short_name`]).
fn draw_list(p: &egui::Painter, area: Rect, lines: &[&str]) {
    let bold = html_view::bold_family();
    let (w, h) = (area.width(), area.height());
    let (heading, names) = (lines[0], &lines[1..]);
    let top = centered(p, area.center().x, area.top() + h * 0.03, heading, h * 0.13, w * 0.9, bold.clone(), Color32::from_rgb(255, 200, 50)) + h * 0.03;
    let (columns, rows) = list_grid(names.len());
    let row_h = ((area.bottom() - top) / rows as f32).min(h * 0.22);
    // Sol kenar, alttaki kutununkiyle aynıdır.
    let col_w = w * 0.84 / columns as f32;
    let font = |size: f32| FontId::new(size, bold.clone());
    let width = |n: &str| p.layout_no_wrap(n.to_string(), font(100.0), Color32::WHITE).size().x / 100.0;
    let (size, max_w) = (row_h * 0.78, col_w * 0.95);
    let names: Vec<String> = names.iter().map(|n| if width(n) * size > max_w { short_name(n) } else { n.to_string() }).collect();
    // Kısası da sığmayan varsa bütün adlar birlikte küçülür.
    let size = size.min(max_w / names.iter().map(|n| width(n)).fold(0.01, f32::max));
    let y0 = top + (area.bottom() - top - row_h * rows as f32) / 2.0;
    for (i, name) in names.iter().enumerate() {
        let (col, row) = (i / rows, i % rows);
        let x = area.left() + w * 0.08 + col as f32 * col_w;
        p.text(pos2(x, y0 + (row as f32 + 0.5) * row_h), Align2::LEFT_CENTER, name, font(size), Color32::WHITE);
    }
}

/// Tam ekran mesaj: üstte başlık bandı, ortada ilk satır en büyük, sonraki satırlar daha küçük; son
/// satır "Etiket: değer" ise vurgulu kutuda. Kutudan önce üç ya da daha çok satır varsa ilki başlık, kalanı alt
/// alta eşit büyüklükte listedir. Dikkat çekmesi için çerçeve ilk 30 saniye yanıp söner.
/// `shown`: ekranda geçen, `secs`: ekranda kalacağı süre (saniye). Süre dolduysa ya da öğretmen "Kapat"
/// düğmesine / Esc tuşuna bastıysa `true`. Yazı tipleri `html_view::install_fonts` ile kurulmuş olmalı.
pub fn show_large(ctx: &egui::Context, title: &str, body: &str, shown: f64, secs: Option<u32>) -> bool {
    let left = secs.map(|s| (f64::from(s) - shown).ceil().max(0.0) as u32);
    if left == Some(0) {
        return true;
    }
    let bold = html_view::bold_family();
    let (amber, dark) = (Color32::from_rgb(255, 200, 50), Color32::from_rgb(15, 23, 42));
    let (lines, boxed) = split_body(body);
    let list = is_list(&lines, boxed.is_some());
    egui::CentralPanel::default()
        .frame(egui::Frame::default().fill(dark))
        .show(ctx, |ui| {
            let rect = ui.max_rect();
            let p = ui.painter_at(rect);
            let (w, h, cx) = (rect.width(), rect.height(), rect.center().x);
            let max_w = w * 0.9;

            // Listede adlara yer kalsın diye başlık ve kutu daha alçaktır.
            let shrink = if list { 0.65 } else { 1.0 };
            let band = Rect::from_min_size(rect.min, vec2(w, h * 0.2 * shrink));
            p.rect_filled(band, 0.0, Color32::from_rgb(200, 30, 45));
            centered(&p, cx, band.top() + h * 0.045 * shrink, title, h * 0.1 * shrink, max_w, bold.clone(), Color32::WHITE);

            // Satırlar bant ile kutu arasında dikeyde ortalanır.
            let box_h = h * 0.24 * shrink;
            let bottom = rect.bottom() - h * 0.15;
            let area = bottom - if boxed.is_some() { box_h + h * 0.03 } else { 0.0 } - band.bottom();
            let n = lines.len().max(1) as f32;
            // Satır yüksekliği yazı boyunun yaklaşık 1,2 katıdır; ilk satır diğerlerinin iki katı büyüktür.
            let small = (h * 0.075).min(area * 0.9 / (1.25 * (n + 1.0)));
            let mut y = band.bottom() + (area - 1.25 * small * (n + 1.0)) / 2.0;
            if list {
                draw_list(&p, Rect::from_min_max(band.left_bottom(), pos2(rect.right(), band.bottom() + area)), &lines);
            }
            for (i, line) in lines.iter().enumerate().filter(|_| !list) {
                let (size, font, color) = if i == 0 {
                    (small * 2.0, bold.clone(), Color32::WHITE)
                } else {
                    (small, FontFamily::Proportional, Color32::from_rgb(203, 213, 225))
                };
                y = centered(&p, cx, y, line, size, max_w, font, color);
            }
            if let Some((label, value)) = boxed {
                let r = Rect::from_min_max(pos2(rect.left() + w * 0.08, bottom - box_h), pos2(rect.right() - w * 0.08, bottom));
                p.rect_filled(r, h * 0.025, amber);
                let y = centered(&p, cx, r.top() + box_h * 0.1, label, h * 0.045 * shrink, r.width() * 0.9, FontFamily::Proportional, dark);
                centered(&p, cx, y, value, h * 0.115 * shrink, r.width() * 0.92, bold.clone(), dark);
            }

            if shown < 30.0 {
                if (shown * 2.0) as i64 % 2 == 0 {
                    p.rect_stroke(rect, 0.0, Stroke::new(h * 0.015, amber), StrokeKind::Inside);
                }
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            let size = vec2(h * 0.5, h * 0.1);
            let button = Rect::from_center_size(pos2(cx, rect.bottom() - h * 0.075), size);
            let label = match left {
                Some(s) => format!("{}  {}:{:02}", tr!("✖ Kapat"), s / 60, s % 60),
                None => tr!("✖ Kapat").to_string(),
            };
            let text = RichText::new(label).size(h * 0.05).family(bold.clone()).color(dark);
            ui.put(button, egui::Button::new(text).fill(Color32::WHITE).corner_radius(h * 0.012)).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape))
        })
        .inner
}

impl PopupApp {
    /// Pencere yöneticisi tam ekranı uygulamadıysa pencereyi monitör boyutuna zorlar (kilit ekranındaki gibi).
    fn force_fullscreen(&mut self, ctx: &egui::Context) {
        if self.last_force.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_force = Instant::now();
        let cur = ctx.screen_rect().size();
        if let Some(m) = ctx.input(|i| i.viewport().monitor_size).filter(|m| cur.x + 1.0 < m.x || cur.y + 1.0 < m.y) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::Pos2::ZERO));
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(m));
        }
    }
}

impl eframe::App for PopupApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.fit_pending {
            if let Some(size) = ctx.input(|i| i.viewport().monitor_size).filter(|s| s.x > 1.0) {
                self.fit_pending = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::Pos2::ZERO));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            }
        }
        if is_large(&self.data) {
            // Sunum, video ya da tam ekran tarayıcı mesajın önüne geçmesin.
            crate::ust_katman::en_uste_al(frame);
            self.force_fullscreen(ctx);
            let shown = ctx.input(|i| i.time);
            if show_large(ctx, &self.data.title, &self.data.body, shown, self.data.secs) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            return;
        }
        let (icon, color) = match self.data.kind.as_str() {
            "notification" => ("🔔", Color32::from_rgb(40, 100, 190)),
            "file" => ("📥", Color32::from_rgb(30, 140, 70)),
            _ => ("✉", Color32::from_rgb(200, 120, 20)),
        };
        egui::TopBottomPanel::top("head")
            .frame(egui::Frame::default().fill(color).inner_margin(14.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icon).size(30.0).color(Color32::WHITE));
                    ui.label(RichText::new(&self.data.title).size(22.0).strong().color(Color32::WHITE));
                });
            });
        egui::TopBottomPanel::bottom("buttons").frame(egui::Frame::default().fill(ctx.style().visuals.panel_fill).inner_margin(12.0)).show(ctx, |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.data.require_approval {
                    let b = egui::Button::new(RichText::new(tr!("✔ Okudum, onaylıyorum")).size(16.0).color(Color32::WHITE))
                        .fill(Color32::from_rgb(30, 140, 60))
                        .min_size(vec2(220.0, 36.0));
                    if ui.add(b).clicked() {
                        let mut out = io::stdout();
                        let _ = writeln!(out, "ACK");
                        let _ = out.flush();
                        self.closing = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else if ui.add(egui::Button::new(RichText::new(tr!("Tamam")).size(16.0)).min_size(vec2(110.0, 34.0))).clicked() {
                    self.closing = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if self.data.kind == "file" && ui.add(egui::Button::new(RichText::new(tr!("📁 Klasörü Aç")).size(16.0)).min_size(vec2(140.0, 34.0))).clicked() {
                    open_path(&incoming_dir());
                    self.closing = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add_space(6.0);
                ui.label(RichText::new(&self.data.body).size(17.0));
            });
        });
        // Onay gerektiren bildirim pencereden kapatılamaz.
        if self.data.require_approval && !self.closing && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_call_is_a_list() {
        let (lines, boxed) = split_body("6-A sınıfı\nAli Can  ·  125\nAyşe Kaya\nGideceği yer: Müdür odası");
        assert_eq!(boxed, Some(("Gideceği yer", "Müdür odası")));
        assert!(is_list(&lines, true));
        assert_eq!(lines[1..], ["Ali Can  ·  125", "Ayşe Kaya"]);
        // Tek öğrenci çağrısı ve düz mesaj eskisi gibi görünür.
        let (lines, boxed) = split_body("Ali Can\n6-A sınıfı  ·  Numara: 125\nGideceği yer: Müdür odası");
        assert!(!is_list(&lines, boxed.is_some()));
        let (lines, boxed) = split_body("Tören var\nHerkes bahçeye\ninsin");
        assert!(boxed.is_none() && !is_list(&lines, false));
    }

    #[test]
    fn every_name_has_a_cell() {
        for n in 1..=40 {
            let (columns, rows) = list_grid(n);
            assert!(columns * rows >= n && (columns - 1) * rows < n, "{n}");
        }
        assert_eq!((list_grid(8), list_grid(9), list_grid(40)), ((1, 8), (2, 5), (3, 14)));
    }

    #[test]
    fn long_names_are_shortened() {
        assert_eq!(short_name("Mehmet Karaosmanoğlu"), "M. Karaosmanoğlu");
        assert_eq!(short_name("Işıl Çağla Öztürk  ·  130"), "I. Ç. Öztürk  ·  130");
        assert_eq!(short_name("İpek"), "İpek");
    }

    /// Kırk ad da ekrana sığar, birbirinin üstüne binmez.
    #[test]
    fn large_list_draws() {
        let ctx = egui::Context::default();
        html_view::install_fonts(&ctx);
        let names: Vec<String> = (1..=40).map(|i| format!("Abdurrahman Karaosmanoğlu  ·  {i}")).collect();
        let body = format!("10-A sınıfı\n{}\nGideceği yer: Güvenlik (okul girişi)", names.join("\n"));
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1366.0, 768.0));
        let mut out = egui::FullOutput::default();
        for _ in 0..2 {
            out = ctx.run(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ctx| {
                show_large(ctx, "ÖĞRENCİLER ÇAĞRILIYOR", &body, 40.0, Some(120));
            });
        }
        let texts: Vec<Rect> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().contains("Karaosmanoğlu") => Some(t.visual_bounding_rect()),
                _ => None,
            })
            .collect();
        assert_eq!(texts.len(), 40);
        // Sola dayalı: aynı sütundaki adlar aynı yerden başlar.
        assert!((texts[0].left() - texts[13].left()).abs() < 2.0, "{:?} {:?}", texts[0], texts[13]);
        for (i, a) in texts.iter().enumerate() {
            assert!(screen.contains_rect(*a), "{a:?}");
            assert!(a.height() > 12.0, "{a:?}");
            assert!(texts[i + 1..].iter().all(|b| !a.shrink(1.0).intersects(*b)), "{i}");
        }
    }
}
