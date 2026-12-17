//! Geriye sayan süre sayacı. Kilit açıkken bildirim alanındaki simgenin menüsünden ayrı bir pencerede
//! (`kilitx-istemci geri-sayim`), kilitliyken kilit ekranının içinde kurulur ve izlenir. Süreyi ajan tutar:
//! bilgisayar kilitlense ya da kilidi açılsa da sayaç sürer. Süre dolunca ajan sesi çalar; animasyon kilit
//! ekranında ya da tam ekran ayrı bir pencerede (`kilitx-istemci geri-sayim bitti`) gösterilir.

use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, RichText, Sense, Stroke};
use kilitx_common::tr;

use crate::ipc::{CountdownCmd, CountdownState};

/// En uzun süre: 23 saat 59 dakika
pub const MAX_SECS: u32 = (23 * 60 + 59) * 60;
/// Bitiş animasyonu kapatılmazsa bu kadar sonra kendiliğinden kalkar.
pub const FINISH_SHOW: Duration = Duration::from_secs(15);
/// Son bu kadar saniyede sayaç turuncuya döner.
const WARN_SECS: u32 = 60;

/// Süre seçiminin genişliği
const SETUP_W: f32 = 280.0;
const SETUP_SIZE: egui::Vec2 = vec2(320.0, 300.0);
const RUN_SIZE: egui::Vec2 = vec2(300.0, 190.0);

/// Süren sayaç (her süreç kendi saatiyle sayar).
#[derive(Clone, Copy, Debug)]
pub struct Running {
    end: Instant,
    total: u32,
}

impl Running {
    pub fn start(secs: u32) -> Self {
        let total = secs.clamp(1, MAX_SECS);
        Running { end: Instant::now() + Duration::from_secs(total as u64), total }
    }

    pub fn remaining(&self) -> Duration {
        self.end.saturating_duration_since(Instant::now())
    }

    fn secs(&self) -> u32 {
        self.remaining().as_millis().div_ceil(1000) as u32
    }

    /// Kalan sürenin oranı (1: yeni başladı, 0: bitti)
    fn fraction(&self) -> f32 {
        (self.remaining().as_secs_f32() / self.total as f32).clamp(0.0, 1.0)
    }
}

impl From<CountdownState> for Running {
    fn from(s: CountdownState) -> Self {
        let ms = s.remaining_ms.min(MAX_SECS as u64 * 1000);
        Running { end: Instant::now() + Duration::from_millis(ms), total: s.total.max(1) }
    }
}

impl From<Running> for CountdownState {
    fn from(r: Running) -> Self {
        CountdownState { total: r.total, remaining_ms: r.remaining().as_millis() as u64 }
    }
}

/// Saat ve dakika ("01:25") ile küçük yazılan saniye (":09").
fn fmt(secs: u32) -> (String, String) {
    (format!("{:02}:{:02}", secs / 3600, secs / 60 % 60), format!(":{:02}", secs % 60))
}

/// Süre seçimi: saat ve dakika düğmeleri, hazır süreler.
pub struct Setup {
    hours: u32,
    minutes: u32,
}

impl Default for Setup {
    fn default() -> Self {
        Setup { hours: 0, minutes: 10 }
    }
}

fn stepper(ui: &mut egui::Ui, label: &str, value: &mut u32, max: u32) {
    ui.vertical(|ui| {
        ui.set_width((SETUP_W - 10.0) / 2.0);
        ui.vertical_centered(|ui| {
            let button = |t: &str| egui::Button::new(RichText::new(t).size(22.0).strong()).min_size(vec2(110.0, 34.0));
            ui.label(RichText::new(label).size(14.0).color(Color32::from_gray(90)));
            if ui.add(button("+")).clicked() {
                *value = if *value >= max { 0 } else { *value + 1 };
            }
            ui.label(RichText::new(format!("{value:02}")).size(42.0).strong().color(Color32::from_gray(25)));
            if ui.add(button("–")).clicked() {
                *value = if *value == 0 { max } else { *value - 1 };
            }
        });
    });
}

impl Setup {
    /// "Başlat"a basılınca seçilen süreyi (saniye) döndürür.
    pub fn show(&mut self, ui: &mut egui::Ui) -> Option<u32> {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            stepper(ui, tr!("Saat"), &mut self.hours, 23);
            stepper(ui, tr!("Dakika"), &mut self.minutes, 59);
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.spacing_mut().button_padding.x = 2.0;
            for m in [5u32, 10, 20, 40, 60] {
                let b = egui::Button::new(RichText::new(tr!("{n} dk", n = m)).size(14.0)).min_size(vec2((SETUP_W - 20.0) / 5.0, 30.0));
                if ui.add(b).clicked() {
                    (self.hours, self.minutes) = (m / 60, m % 60);
                }
            }
        });
        ui.add_space(6.0);
        let secs = (self.hours * 60 + self.minutes) * 60;
        let start = egui::Button::new(RichText::new(tr!("▶  Başlat")).size(18.0).color(Color32::WHITE))
            .fill(Color32::from_rgb(30, 140, 70))
            .corner_radius(8.0)
            .min_size(vec2(SETUP_W, 40.0));
        ui.vertical_centered(|ui| ui.add_enabled(secs > 0, start).clicked()).inner.then_some(secs)
    }
}

fn color(secs: u32) -> Color32 {
    if secs <= WARN_SECS {
        Color32::from_rgb(200, 95, 20)
    } else {
        Color32::from_rgb(18, 52, 96)
    }
}

/// Kalan süre: büyük saat:dakika, yanında küçük saniye ve altında azalan çubuk.
fn paint_time(p: &egui::Painter, rect: Rect, r: &Running, text: Color32) {
    let (hm, s) = fmt(r.secs());
    let size = (rect.height() * 0.72).min(rect.width() * 0.27);
    let big = p.layout_no_wrap(hm, FontId::monospace(size), text);
    let small = p.layout_no_wrap(s, FontId::monospace(size * 0.45), text);
    let bar_h = (rect.height() * 0.07).max(4.0);
    let x = rect.center().x - (big.size().x + small.size().x) / 2.0;
    let y = rect.top() + (rect.height() - bar_h - big.size().y) / 2.0;
    let small_pos = pos2(x + big.size().x, y + (big.size().y - small.size().y) * 0.82);
    p.galley(pos2(x, y), big, text);
    p.galley(small_pos, small, text);
    let bar = Rect::from_min_max(pos2(rect.left(), rect.bottom() - bar_h), rect.max);
    p.rect_filled(bar, bar_h / 2.0, text.gamma_multiply(0.25));
    p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * r.fraction(), bar_h)), bar_h / 2.0, text);
}

/// Kilit ekranında sayacın kutusu.
pub fn paint_badge(p: &egui::Painter, rect: Rect, r: &Running) {
    p.rect_filled(rect.translate(vec2(0.0, 3.0)), 14.0, Color32::from_black_alpha(60));
    p.rect(rect, 14.0, color(r.secs()), Stroke::new(1.5_f32, Color32::from_white_alpha(150)), egui::StrokeKind::Inside);
    paint_time(p, rect.shrink2(vec2(16.0, 9.0)), r, Color32::WHITE);
}

/// Süren sayaç ve "Sayacı durdur" düğmesi; düğmeye basıldıysa `true`.
pub fn show_running(ui: &mut egui::Ui, r: &Running) -> bool {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(w, 84.0), Sense::hover());
    paint_time(ui.painter(), rect, r, color(r.secs()));
    ui.add_space(6.0);
    let stop = egui::Button::new(RichText::new(tr!("Sayacı durdur")).size(16.0).color(Color32::WHITE))
        .fill(Color32::from_rgb(200, 55, 55))
        .corner_radius(8.0)
        .min_size(vec2(w, 34.0));
    ui.vertical_centered(|ui| ui.add(stop).clicked()).inner
}

/// "Süre doldu" animasyonu: yayılan halkalar, sallanan çan ve dökülen konfeti. `t`: başlangıçtan beri saniye.
pub fn paint_finished(p: &egui::Painter, rect: Rect, t: f32) {
    let fade = (t / 0.35).min(1.0);
    let pulse = (t * 5.0).sin() * 0.5 + 0.5;
    let mix = |a: f32, b: f32| (a + (b - a) * pulse) as u8;
    p.rect_filled(rect, 0.0, Color32::from_rgb(mix(140.0, 206.0), mix(24.0, 62.0), 30).gamma_multiply(fade));

    let unit = rect.height().min(rect.width() * 0.7);
    let c = pos2(rect.center().x, rect.top() + rect.height() * 0.38);
    for i in 0..4 {
        let k = (t * 0.55 + i as f32 / 4.0).fract();
        let alpha = ((1.0 - k) * 150.0 * fade) as u8;
        p.circle_stroke(c, unit * (0.14 + 0.5 * k), Stroke::new(unit * 0.012 * (1.0 - k) + 1.0, Color32::from_white_alpha(alpha)));
    }

    const CONFETTI: [Color32; 5] = [
        Color32::from_rgb(255, 214, 102),
        Color32::from_rgb(120, 220, 160),
        Color32::from_rgb(130, 190, 255),
        Color32::from_rgb(255, 150, 190),
        Color32::from_rgb(255, 180, 110),
    ];
    for i in 0..90usize {
        // Sözde rastgele ama her karede aynı: konum ve hız sıra numarasından türetilir.
        let rnd = |salt: f32| ((i as f32 * 12.9898 + salt * 78.233).sin() * 43758.547).rem_euclid(1.0);
        let y = (rnd(1.0) + t * (0.12 + 0.2 * rnd(2.0))).fract();
        let x = rnd(3.0) + 0.02 * (t * 2.0 + i as f32).sin();
        let size = unit * (0.008 + 0.01 * rnd(4.0));
        let spin = (t * (2.0 + 3.0 * rnd(5.0)) + i as f32).cos().abs().max(0.15);
        let at = pos2(rect.left() + x * rect.width(), rect.top() + y * rect.height());
        p.rect_filled(Rect::from_center_size(at, vec2(size * spin, size * 1.6)), 1.0, CONFETTI[i % CONFETTI.len()].gamma_multiply(fade));
    }

    // Açılışta büyüyerek gelir, sonra nabız gibi atar. Yazılar sabit boyuttadır: her karede yeni boyut, yazı
    // dokusunu doldururdu.
    let grow = 1.0 - (1.0 - (t / 0.45).min(1.0)).powi(3);
    p.circle_filled(c, unit * 0.15 * grow * (1.0 + 0.08 * pulse), Color32::WHITE);
    if grow > 0.6 {
        let swing = vec2((t * 22.0).sin() * unit * 0.012, 0.0);
        p.text(c + swing, Align2::CENTER_CENTER, "🔔", FontId::proportional((unit * 0.16).round()), Color32::from_rgb(190, 45, 30));
    }
    let white = Color32::WHITE.gamma_multiply(fade);
    let title = pos2(rect.center().x, rect.top() + rect.height() * (0.7 - 0.012 * pulse));
    p.text(title, Align2::CENTER_CENTER, tr!("SÜRE DOLDU!"), FontId::proportional((unit * 0.13).round()), white);
    let hint = pos2(rect.center().x, rect.top() + rect.height() * 0.85);
    p.text(hint, Align2::CENTER_CENTER, tr!("Kapatmak için ekrana tıklayın"), FontId::proportional((unit * 0.028).max(14.0).round()), white);
}

/// Animasyon kapatıldı mı? Tam o anda yapılan bir tıklama, animasyonu görünmeden kapatmasın.
pub fn finish_dismissed(ctx: &egui::Context, shown: Duration) -> bool {
    shown > Duration::from_millis(800) && ctx.input(|i| i.pointer.any_pressed() || i.key_pressed(egui::Key::Escape))
}

// ---------------------------------------------------------------- pencere

struct CountdownApp {
    running: Arc<Mutex<Option<Running>>>,
    setup: Setup,
    /// Pencere şu an sayma düzeninde mi (boyut yalnızca düzen değişince ayarlanır)
    compact: bool,
}

struct FinishedApp {
    since: Instant,
}

/// `kilitx-istemci geri-sayim [bitti]`: ajan başlatır. Durum stdin'den JSON satırlarıyla gelir, komutlar stdout'a yazılır.
pub fn run(args: &[String]) {
    let finished = args.first().is_some_and(|a| a == "bitti");
    let vb = egui::ViewportBuilder::default().with_title(tr!("KilitX - Süre Sayacı")).with_icon(crate::app_icon()).with_always_on_top();
    let vb = if finished {
        vb.with_fullscreen(true).with_decorations(false).with_taskbar(false)
    } else {
        crate::off_taskbar(vb).with_inner_size(SETUP_SIZE).with_resizable(false).with_maximize_button(false)
    };
    let options = eframe::NativeOptions { viewport: vb, centered: !finished, ..Default::default() };
    let res = eframe::run_native(
        "KilitX Süre Sayacı",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            let running: Arc<Mutex<Option<Running>>> = Arc::default();
            let (ctx, shared) = (cc.egui_ctx.clone(), running.clone());
            std::thread::spawn(move || {
                for line in io::stdin().lock().lines().map_while(Result::ok) {
                    if let Ok(s) = serde_json::from_str::<Option<CountdownState>>(&line) {
                        *shared.lock().unwrap_or_else(|e| e.into_inner()) = s.map(Running::from);
                        ctx.request_repaint();
                    }
                }
                // Ajan kapandı
                std::process::exit(0);
            });
            Ok(if finished {
                Box::new(FinishedApp { since: Instant::now() }) as Box<dyn eframe::App>
            } else {
                Box::new(CountdownApp { running, setup: Setup::default(), compact: false })
            })
        }),
    );
    if let Err(e) = res {
        eprintln!("[kilitx-istemci] Süre sayacı açılamadı: {e}");
    }
}

fn send(cmd: CountdownCmd) {
    let mut out = io::stdout();
    let _ = writeln!(out, "{}", serde_json::to_string(&cmd).unwrap_or_default());
    let _ = out.flush();
}

impl eframe::App for CountdownApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(200));
        let running = *self.running.lock().unwrap_or_else(|e| e.into_inner());
        if self.compact != running.is_some() {
            if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                self.compact = running.is_some();
                let size = if self.compact { RUN_SIZE } else { SETUP_SIZE };
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                // Çalışmayı engellemesin: sağ alt köşede, görev çubuğunun üstünde durur.
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(m.x - size.x - 24.0, m.y - size.y - 100.0)));
            }
        }
        egui::CentralPanel::default().frame(egui::Frame::central_panel(&ctx.style()).inner_margin(20.0)).show(ctx, |ui| match running {
            Some(r) => {
                if show_running(ui, &r) {
                    send(CountdownCmd::Stop);
                }
                ui.vertical_centered(|ui| ui.weak(tr!("Pencereyi kapatsanız da sayaç sürer.")));
            }
            None => {
                if let Some(secs) = self.setup.show(ui) {
                    send(CountdownCmd::Start { secs });
                }
            }
        });
    }
}

impl eframe::App for FinishedApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let shown = self.since.elapsed();
        egui::CentralPanel::default().frame(egui::Frame::default().fill(Color32::from_rgb(140, 24, 30))).show(ctx, |ui| {
            paint_finished(ui.painter(), ui.max_rect(), shown.as_secs_f32());
        });
        if shown > FINISH_SHOW || finish_dismissed(ctx, shown) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(Duration::from_millis(16));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_and_minutes() {
        assert_eq!(fmt(0), ("00:00".into(), ":00".into()));
        assert_eq!(fmt(5109), ("01:25".into(), ":09".into()));
        assert_eq!(fmt(MAX_SECS), ("23:59".into(), ":00".into()));
    }

    /// Pencere düzeninde (320x300, 20 kenar boşluğu) düğmelere tıklar; "Başlat"ın döndürdüğü süreyi verir.
    fn click(ctx: &egui::Context, setup: &mut Setup, at: egui::Pos2) -> Option<u32> {
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let mut out = None;
        for events in [vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)], vec![]] {
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, SETUP_SIZE)), events, ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().frame(egui::Frame::default().inner_margin(20.0)).show(ctx, |ui| out = out.or(setup.show(ui)));
            });
        }
        out
    }

    #[test]
    fn buttons_set_the_time() {
        let (ctx, mut s) = (egui::Context::default(), Setup::default());
        let (hour_up, hour_down, min_up, min_down) = (pos2(88.0, 57.0), pos2(88.0, 144.0), pos2(233.0, 57.0), pos2(233.0, 144.0));
        for _ in 0..3 {
            click(&ctx, &mut s, min_down);
        }
        click(&ctx, &mut s, hour_up);
        assert_eq!((s.hours, s.minutes), (1, 7));
        assert_eq!(click(&ctx, &mut s, pos2(160.0, 229.0)), Some(67 * 60));
        click(&ctx, &mut s, pos2(280.0, 185.0)); // 60 dk
        assert_eq!((s.hours, s.minutes), (1, 0));
        // Uçlarda başa / sona döner; 00:00 ile başlatılamaz.
        click(&ctx, &mut s, hour_down);
        assert_eq!(click(&ctx, &mut s, pos2(160.0, 229.0)), None);
        click(&ctx, &mut s, hour_down);
        click(&ctx, &mut s, min_down);
        assert_eq!((s.hours, s.minutes), (23, 59));
        click(&ctx, &mut s, min_up);
        assert_eq!((s.hours, s.minutes), (23, 0));
    }

    #[test]
    fn state_round_trip() {
        let r = Running::start(600);
        assert_eq!(r.secs(), 600);
        let back = Running::from(CountdownState::from(r));
        assert_eq!(back.total, 600);
        assert!((599..=600).contains(&back.secs()));
        // Aşırı süreler sınırlanır; bitmiş sayaç sıfırda kalır.
        assert_eq!(Running::start(u32::MAX).total, MAX_SECS);
        let done = Running::from(CountdownState { total: 5, remaining_ms: 0 });
        assert_eq!((done.secs(), done.fraction()), (0, 0.0));
    }
}
