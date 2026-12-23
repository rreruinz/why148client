#![windows_subsystem = "windows"]
mod discord;
mod scanner;

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, RichText, Rounding, Sense, Shape, Stroke};
use scanner::{Event, Options};
use std::sync::{mpsc, Arc};

// Put your invite link here
const DISCORD_INVITE: &str = "";
// Application ID from discord.com/developers/applications
const DISCORD_APP_ID: &str = "1583983525684842640";

const BG: Color32 = Color32::from_rgb(7, 7, 9);
const PANEL: Color32 = Color32::from_rgb(12, 12, 15);
const CARD: Color32 = Color32::from_rgb(17, 17, 21);
const EDGE: Color32 = Color32::from_rgb(36, 36, 43);
const SILVER: Color32 = Color32::from_rgb(222, 224, 230);
const MUTED: Color32 = Color32::from_rgb(110, 113, 124);
const GREEN: Color32 = Color32::from_rgb(143, 196, 164);

const BOLD: &str = "bold";

fn bold(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(BOLD.into()))
}

// Smooth rounded fonts (both SIL OFL): Varela Round for text, M PLUS Rounded 1c Bold for headings
fn setup_fonts(ctx: &egui::Context) {
    let mut f = egui::FontDefinitions::default();
    f.font_data.insert("rounded".into(), egui::FontData::from_static(include_bytes!("../assets/fonts/Rounded-Regular.ttf")));
    f.font_data.insert("rounded-bold".into(), egui::FontData::from_static(include_bytes!("../assets/fonts/Rounded-Bold.ttf")));
    let prop = f.families.entry(egui::FontFamily::Proportional).or_default();
    prop.insert(0, "rounded".into());
    let mut heavy = vec!["rounded-bold".to_string()];
    heavy.extend(prop.clone());
    f.families.insert(egui::FontFamily::Name(BOLD.into()), heavy);
    ctx.set_fonts(f);
}

#[derive(PartialEq, Clone, Copy)]
enum Tab { Home, Discord, Roblox }

#[derive(Clone, Copy)]
enum Icon { Sliders, Min, Max, Close }

// Icons drawn by hand on a 16x16 grid
fn icon(p: &egui::Painter, c: Pos2, kind: Icon, color: Color32) {
    let s = Stroke::new(1.5_f32, color);
    let at = |x: f32, y: f32| pos2(c.x + x - 8.0, c.y + y - 8.0);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), s));
    };
    match kind {
        Icon::Sliders => {
            line(&[(2.0, 5.0), (14.0, 5.0)]);
            line(&[(2.0, 11.0), (14.0, 11.0)]);
            p.circle_filled(at(10.0, 5.0), 2.5, color);
            p.circle_filled(at(6.0, 11.0), 2.5, color);
        }
        Icon::Min => line(&[(2.0, 8.0), (14.0, 8.0)]),
        Icon::Max => {
            line(&[(3.0, 13.0), (13.0, 3.0)]);
            line(&[(8.0, 3.0), (13.0, 3.0), (13.0, 8.0)]);
            line(&[(3.0, 8.0), (3.0, 13.0), (8.0, 13.0)]);
        }
        Icon::Close => {
            line(&[(3.0, 3.0), (13.0, 13.0)]);
            line(&[(13.0, 3.0), (3.0, 13.0)]);
        }
    }
}

// Crop an image to fill a rect without stretching
fn cover(tex: &egui::TextureHandle, rect: Rect, zoom: f32) -> Rect {
    let (t, r) = (tex.size_vec2().x / tex.size_vec2().y, rect.width() / rect.height());
    let size = if t > r { vec2(r / t, 1.0) } else { vec2(1.0, t / r) };
    Rect::from_center_size(pos2(0.5, 0.5), size / zoom)
}

struct App {
    tab: Tab,
    opts: Options,
    rx: Option<mpsc::Receiver<Event>>,
    found: Vec<String>,
    checked: usize,
    taken: usize,
    status: String,
    mark: egui::TextureHandle,
    login: Option<mpsc::Receiver<Result<discord::User, String>>>,
    user: Option<(String, String, Option<egui::TextureHandle>)>,
    login_error: String,
    switched: f64,
    art: [[egui::TextureHandle; 2]; 2],
    blur: [egui::TextureHandle; 2],
    underline: Option<(f32, f32)>,
    sel: usize,
    prev: usize,
    picked: f64,
    presence: usize,
}

fn texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> egui::TextureHandle {
    let img = image::load_from_memory(bytes).expect("logo").to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, &img);
    ctx.load_texture(name, color, egui::TextureOptions::LINEAR)
}

// Small, heavily blurred copy of a background, used behind the navbar
fn blurred(ctx: &egui::Context, name: &str, bytes: &[u8]) -> egui::TextureHandle {
    let img = image::load_from_memory(bytes).expect("bg").to_rgba8();
    let w = 256;
    let h = (img.height() * w / img.width()).max(1);
    let small = image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle);
    let soft = image::imageops::blur(&small, 6.0);
    let size = [soft.width() as usize, soft.height() as usize];
    ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied(size, &soft), egui::TextureOptions::LINEAR)
}

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none().fill(CARD).stroke(Stroke::new(1.0_f32, EDGE)).rounding(Rounding::same(14.0)).inner_margin(16.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

impl App {
    fn new(cc: &eframe::CreationContext) -> Self {
        let mut v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, EDGE);
        v.override_text_color = Some(SILVER);
        v.extreme_bg_color = BG;
        v.selection.bg_fill = Color32::from_rgb(62, 62, 74);
        v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.rounding = Rounding::same(7.0);
        }
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(26, 26, 32);
        v.widgets.inactive.bg_fill = Color32::from_rgb(40, 40, 48);
        cc.egui_ctx.set_visuals(v);
        setup_fonts(&cc.egui_ctx);
        cc.egui_ctx.style_mut(|s| {
            use egui::{FontFamily::Proportional, TextStyle::*};
            s.text_styles = [
                (Heading, bold(26.0)),
                (Body, FontId::new(15.0, Proportional)),
                (Button, FontId::new(15.0, Proportional)),
                (Small, FontId::new(12.0, Proportional)),
                (Monospace, FontId::new(14.0, egui::FontFamily::Monospace)),
            ].into();
            s.spacing.item_spacing = vec2(10.0, 10.0);
            s.animation_time = 0.18;
            s.spacing.button_padding = vec2(14.0, 7.0);
        });
        Self {
            tab: Tab::Home,
            opts: Options { min: 5, max: 6, letters: true, numbers: true, underscore: false, delay_ms: 500 },
            rx: None,
            found: Vec::new(),
            checked: 0,
            taken: 0,
            status: "Ready".into(),
            mark: texture(&cc.egui_ctx, "mark", include_bytes!("../assets/mark.png")),
            login: Some(detect(&cc.egui_ctx)),
            user: None,
            login_error: String::new(),
            switched: 0.0,
            art: [
                [texture(&cc.egui_ctx, "rb", include_bytes!("../assets/roblox_bg.jpg")), texture(&cc.egui_ctx, "rc", include_bytes!("../assets/roblox_card.jpg"))],
                [texture(&cc.egui_ctx, "db", include_bytes!("../assets/discord_bg.jpg")), texture(&cc.egui_ctx, "dc", include_bytes!("../assets/discord_card.jpg"))],
            ],
            blur: [
                blurred(&cc.egui_ctx, "rbb", include_bytes!("../assets/roblox_bg.jpg")),
                blurred(&cc.egui_ctx, "dbb", include_bytes!("../assets/discord_bg.jpg")),
            ],
            underline: None,
            sel: 0,
            prev: 0,
            picked: -1.0,
            presence: 0,
        }
    }

    fn go(&mut self, ctx: &egui::Context, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.switched = ctx.input(|i| i.time);
        }
    }

    fn title_bar(&mut self, ui: &mut egui::Ui) {
        let r = ui.max_rect();
        let ctx = ui.ctx().clone();
        let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let drag = ui.interact(r, ui.id().with("drag"), Sense::click_and_drag());
        if drag.double_clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!max));
        } else if drag.drag_started() {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let y = r.center().y;
        let size = self.mark.size_vec2();
        let logo_rect = Rect::from_min_size(pos2(r.left() + 18.0, y - 13.0), vec2(26.0 * size.x / size.y, 26.0));
        egui::Image::new(&self.mark).paint_at(ui, logo_rect);
        ui.painter().text(pos2(logo_rect.right() + 10.0, y), Align2::LEFT_CENTER, "WHY148", bold(19.0), Color32::WHITE);

        // centred tabs; a single underline glides to the active one
        let tabs = [(Tab::Home, "Home"), (Tab::Discord, "Discord"), (Tab::Roblox, "Roblox")];
        let font = FontId::new(15.0, egui::FontFamily::Proportional);
        let text_w: Vec<f32> = tabs.iter().map(|t| ui.painter().layout_no_wrap(t.1.into(), font.clone(), Color32::WHITE).size().x).collect();
        let (pad, gap) = (22.0, 8.0);
        let total = text_w.iter().map(|w| w + pad * 2.0).sum::<f32>() + gap * 2.0;
        let mut left = r.center().x - total / 2.0;
        let ty = y - 2.0;
        let index = tabs.iter().position(|t| t.0 == self.tab).unwrap_or(0);
        let mut target = (0.0, 0.0);
        for (n, (tab, name)) in tabs.into_iter().enumerate() {
            let slot_w = text_w[n] + pad * 2.0;
            let rect = Rect::from_min_size(pos2(left, y - 20.0), vec2(slot_w, 40.0));
            if n == index {
                target = (rect.center().x, text_w[n] + 6.0);
            }
            let resp = ui.interact(rect, egui::Id::new(name), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
            let hov = ctx.animate_bool(resp.id.with("h"), resp.hovered());
            let act = ctx.animate_bool(resp.id.with("a"), self.tab == tab);
            let color = mix(mix(MUTED, SILVER, hov), Color32::WHITE, act);
            ui.painter().text(pos2(rect.center().x, ty), Align2::CENTER_CENTER, name, font.clone(), color);
            if act < 0.01 && hov > 0.01 {
                let faint = Rect::from_center_size(pos2(rect.center().x, ty + 16.0), vec2(text_w[n] + 6.0, 2.0));
                ui.painter().rect_filled(faint, 1.0, Color32::from_white_alpha((48.0 * hov) as u8));
            }
            if resp.clicked() {
                self.go(&ctx, tab);
            }
            left += slot_w + gap;
        }
        // ease toward the active tab (exponential smoothing, so changing course mid-slide stays smooth)
        let k = 1.0 - (-ctx.input(|i| i.stable_dt).min(0.05) * 14.0).exp();
        let (cx, cw) = match self.underline {
            None => target,
            Some((x, w)) => (x + (target.0 - x) * k, w + (target.1 - w) * k),
        };
        let settled = (target.0 - cx).abs() < 0.2 && (target.1 - cw).abs() < 0.2;
        self.underline = Some(if settled { target } else { (cx, cw) });
        if !settled {
            ctx.request_repaint();
        }
        let line = Rect::from_center_size(pos2(cx, ty + 16.0), vec2(cw, 2.5));
        ui.painter().rect_filled(line.expand2(vec2(7.0, 3.0)), 5.0, Color32::from_white_alpha(22));
        ui.painter().rect_filled(line, 1.5, Color32::WHITE);

        for (n, kind) in [Icon::Close, Icon::Max, Icon::Min].into_iter().enumerate() {
            let c = pos2(r.right() - 26.0 - n as f32 * 36.0, y);
            let resp = ui.interact(Rect::from_center_size(c, vec2(32.0, 30.0)), egui::Id::new(("win", n)), Sense::click());
            let h = ctx.animate_bool(resp.id, resp.hovered());
            let back = if n == 0 { Color32::from_rgb(170, 52, 60) } else { EDGE };
            ui.painter().rect_filled(resp.rect, 8.0, back.gamma_multiply(h));
            icon(ui.painter(), c, kind, mix(MUTED, Color32::WHITE, h));
            if resp.clicked() {
                ctx.send_viewport_cmd(match n {
                    0 => egui::ViewportCommand::Close,
                    1 => egui::ViewportCommand::Maximized(!max),
                    _ => egui::ViewportCommand::Minimized(true),
                });
            }
        }
        // profile picture with status badge; click to change the status
        if let Some((_, _, tex)) = &self.user {
            let rect = Rect::from_center_size(pos2(r.right() - 138.0, y), vec2(30.0, 30.0));
            match tex {
                Some(tex) => egui::Image::new(tex).rounding(9.0).paint_at(ui, rect),
                None => { ui.painter().rect_filled(rect, 9.0, EDGE); }
            }
            let names = ["Online", "Idle", "Do not disturb", "Invisible"];
            let resp = ui.interact(rect, egui::Id::new("me"), Sense::click()).on_hover_text(names[self.presence]);
            if resp.clicked() {
                self.presence = (self.presence + 1) % 4;
            }
            let c = rect.right_bottom() - vec2(2.0, 2.0);
            let p = ui.painter();
            p.circle_filled(c, 7.0, BG);
            match self.presence {
                0 => { p.circle_filled(c, 5.0, Color32::from_rgb(35, 165, 90)); }
                1 => {
                    p.circle_filled(c, 5.0, Color32::from_rgb(240, 178, 50));
                    p.circle_filled(c - vec2(2.0, 2.0), 3.5, BG);
                }
                2 => {
                    p.circle_filled(c, 5.0, Color32::from_rgb(242, 63, 67));
                    p.line_segment([c - vec2(3.0, 0.0), c + vec2(3.0, 0.0)], Stroke::new(2.0_f32, BG));
                }
                _ => { p.circle_stroke(c, 3.5, Stroke::new(2.5_f32, MUTED)); }
            }
        }
    }

    fn poll_login(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.login else { return };
        let Ok(result) = rx.try_recv() else { return };
        self.login = None;
        match result {
            Ok(u) => {
                let tex = u.avatar.map(|img| {
                    let size = [img.width() as usize, img.height() as usize];
                    let color = egui::ColorImage::from_rgba_unmultiplied(size, &img);
                    ctx.load_texture("avatar", color, egui::TextureOptions::LINEAR)
                });
                self.user = Some((u.name, u.id, tex));
            }
            Err(e) => self.login_error = e,
        }
    }

    fn home(&mut self, ui: &mut egui::Ui, r: Rect) {
        let ctx = ui.ctx().clone();
        let titles = ["Roblox", "Discord"];
        let x = r.left() + 36.0;
        let y = r.top() + 170.0;
        ui.painter().text(pos2(x, y), Align2::LEFT_CENTER, titles[self.sel], bold(52.0), Color32::WHITE);
        let line = match &self.user {
            Some((name, _, _)) => format!("why148 client \u{00B7} signed in as {name}"),
            None if self.login.is_some() => "Looking for your Discord account".into(),
            None => self.login_error.clone(),
        };
        ui.painter().text(pos2(x, y + 44.0), Align2::LEFT_CENTER, line, FontId::new(15.0, egui::FontFamily::Proportional), SILVER);
        let launch = egui::Button::new(RichText::new("Launch").color(Color32::BLACK).font(bold(15.0))).fill(Color32::WHITE).rounding(9.0);
        if ui.put(Rect::from_min_size(pos2(x, y + 66.0), vec2(104.0, 38.0)), launch).clicked() {
            let uri = ["roblox://", "discord://"][self.sel];
            let _ = std::process::Command::new("explorer").arg(uri).spawn();
        }
        let more = Rect::from_min_size(pos2(x + 116.0, y + 66.0), vec2(38.0, 38.0));
        let resp = ui.interact(more, egui::Id::new("more"), Sense::click());
        ui.painter().rect_filled(more, 9.0, Color32::from_black_alpha(if resp.hovered() { 200 } else { 120 }));
        icon(ui.painter(), more.center(), Icon::Sliders, Color32::WHITE);
        if resp.clicked() {
            self.go(&ctx, [Tab::Roblox, Tab::Discord][self.sel]);
        }
        if self.user.is_none() && self.login.is_none() {
            if ui.put(Rect::from_min_size(pos2(x + 166.0, y + 66.0), vec2(80.0, 38.0)), egui::Button::new("Retry")).clicked() {
                self.login = Some(detect(&ctx));
            }
        }

        for n in 0..2 {
            let base = Rect::from_min_size(pos2(x + n as f32 * 236.0, r.bottom() - 162.0), vec2(220.0, 132.0));
            let resp = ui.interact(base, egui::Id::new(("game", n)), Sense::click());
            let lift = ctx.animate_bool(resp.id, resp.hovered());
            let rect = base.translate(vec2(0.0, -6.0 * lift));
            let tex = &self.art[n][1];
            let shade = 170 + (85.0 * if self.sel == n { 1.0 } else { lift }) as u8;
            egui::Image::new(tex).uv(cover(tex, rect, 1.0 + 0.06 * lift)).rounding(14.0).tint(Color32::from_gray(shade)).paint_at(ui, rect);
            let on = ctx.animate_bool(resp.id.with("on"), self.sel == n);
            ui.painter().rect_stroke(rect, 14.0, Stroke::new(2.0_f32, mix(EDGE, Color32::WHITE, on)));
            let label = rect.left_bottom() + vec2(14.0, -18.0);
            let font = bold(18.0);
            ui.painter().text(label + vec2(1.0, 2.0), Align2::LEFT_CENTER, titles[n], font.clone(), Color32::BLACK);
            ui.painter().text(label, Align2::LEFT_CENTER, titles[n], font, Color32::WHITE);
            if resp.clicked() && self.sel != n {
                self.prev = self.sel;
                self.sel = n;
                self.picked = ctx.input(|i| i.time);
            }
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        let (tx, rx) = mpsc::channel();
        let (opts, ctx) = (self.opts.clone(), ctx.clone());
        std::thread::spawn(move || scanner::run(opts, tx, move || ctx.request_repaint()));
        self.rx = Some(rx);
        self.status = "Scanning".into();
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        loop {
            match rx.try_recv() {
                Ok(Event::Result(name, code)) => {
                    self.checked += 1;
                    self.status = match code {
                        0 => { self.found.push(name.clone()); format!("{name} is available") }
                        1 => { self.taken += 1; format!("{name} is taken") }
                        c => format!("{name} was rejected (code {c})"),
                    };
                }
                Ok(Event::Status(s)) => self.status = s,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.status = "Finished: no new names left to try".into();
                    self.rx = None;
                    break;
                }
            }
        }
    }

    fn roblox(&mut self, ui: &mut egui::Ui) {
        ui.heading("Username scanner");
        let running = self.rx.is_some();
        card(ui, |ui| {
            ui.add_enabled_ui(!running, |ui| {
                let o = &mut self.opts;
                ui.add(egui::Slider::new(&mut o.min, 3..=20).text("Minimum length"));
                o.max = o.max.max(o.min);
                ui.add(egui::Slider::new(&mut o.max, 3..=20).text("Maximum length"));
                o.min = o.min.min(o.max);
                ui.horizontal(|ui| {
                    ui.checkbox(&mut o.letters, "Letters");
                    ui.checkbox(&mut o.numbers, "Numbers");
                    ui.checkbox(&mut o.underscore, "One underscore");
                });
                ui.add(egui::Slider::new(&mut o.delay_ms, 250..=3000).text("Delay between checks (ms)"));
            });
        });
        ui.horizontal(|ui| {
            let ok = self.opts.letters || self.opts.numbers;
            if running {
                if ui.button("Stop scan").clicked() {
                    self.rx = None;
                    self.status = "Stopped".into();
                }
            } else if ui.add_enabled(ok, egui::Button::new("Start scan")).clicked() {
                self.start(ui.ctx());
            }
            ui.colored_label(MUTED, if ok { self.status.as_str() } else { "Turn on letters or numbers" });
        });
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(format!("{} checked, {} taken, {} available", self.checked, self.taken, self.found.len()));
                if ui.button("Copy all").clicked() {
                    let all = self.found.join("\n");
                    ui.output_mut(|o| o.copied_text = all);
                }
            });
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if self.found.is_empty() {
                    ui.colored_label(MUTED, "Available names show up here. Click one to copy it.");
                }
                for name in self.found.iter().rev() {
                    if ui.button(RichText::new(name).color(GREEN)).clicked() {
                        ui.output_mut(|o| o.copied_text = name.clone());
                    }
                }
            });
        });
    }
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        self.poll_login(ctx);
        egui::CentralPanel::default().frame(egui::Frame::none()).show(ctx, |ui| {
            let r = ui.max_rect();
            let max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            let round = if max { 0.0 } else { 18.0 };
            let now = ctx.input(|i| i.time);

            // background: old picture underneath, new one fading and settling in
            let t = ((now - self.picked) as f32 / 0.6).clamp(0.0, 1.0);
            let ease = t * t * (3.0 - 2.0 * t);
            let old = &self.art[self.prev][0];
            egui::Image::new(old).uv(cover(old, r, 1.0)).rounding(round).paint_at(ui, r);
            let new = &self.art[self.sel][0];
            egui::Image::new(new).uv(cover(new, r, 1.06 - 0.06 * ease)).rounding(round).tint(Color32::from_white_alpha((ease * 255.0) as u8)).paint_at(ui, r);
            // frosted glass: a blurred copy of the same picture behind the navbar
            let bar = Rect::from_min_size(r.min, vec2(r.width(), 64.0));
            let top = Rounding { nw: round, ne: round, sw: 0.0, se: 0.0 };
            let strip = |tex: &egui::TextureHandle, zoom: f32| {
                let uv = cover(tex, r, zoom);
                Rect::from_min_size(uv.min, vec2(uv.width(), uv.height() * bar.height() / r.height()))
            };
            let (b_old, b_new) = (&self.blur[self.prev], &self.blur[self.sel]);
            egui::Image::new(b_old).uv(strip(b_old, 1.0)).rounding(top).paint_at(ui, bar);
            egui::Image::new(b_new).uv(strip(b_new, 1.06 - 0.06 * ease)).rounding(top).tint(Color32::from_white_alpha((ease * 255.0) as u8)).paint_at(ui, bar);

            let dim = ctx.animate_bool(egui::Id::new("dim"), self.tab != Tab::Home);
            ui.painter().rect_filled(r, round, Color32::from_black_alpha((dim * 232.0) as u8));
            ui.painter().rect_filled(bar, top, Color32::from_black_alpha(92));
            ui.painter().rect_filled(bar, top, Color32::from_white_alpha(9));
            ui.painter().line_segment([bar.left_bottom(), bar.right_bottom()], Stroke::new(1.0_f32, Color32::from_white_alpha(20)));
            ui.painter().rect_stroke(r, round, Stroke::new(1.0_f32, Color32::from_white_alpha(14)));

            let page_t = ((now - self.switched) as f32 / 0.25).clamp(0.0, 1.0);
            if t < 1.0 || page_t < 1.0 {
                ctx.request_repaint();
            }
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(bar), |ui| self.title_bar(ui));

            let body = Rect::from_min_max(pos2(r.left() + 28.0, bar.bottom() + 12.0), r.max - vec2(28.0, 24.0));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(body), |ui| {
                ui.set_opacity(1.0 - (1.0 - page_t).powi(3));
                match self.tab {
                    Tab::Home => self.home(ui, r),
                    Tab::Discord => {
                        ui.heading("Discord");
                        card(ui, |ui| {
                            ui.label("Join the why148 server for updates and help.");
                            if DISCORD_INVITE.is_empty() {
                                ui.colored_label(MUTED, "No invite link set yet.");
                            } else if ui.button("Join server").clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(DISCORD_INVITE));
                            }
                        });
                    }
                    Tab::Roblox => self.roblox(ui),
                }
            });
        });
    }
}

fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

fn detect(ctx: &egui::Context) -> mpsc::Receiver<Result<discord::User, String>> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(discord::detect(DISCORD_APP_ID));
        ctx.request_repaint();
    });
    rx
}

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("icon");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([960.0, 620.0])
            .with_min_inner_size([860.0, 580.0])
            .with_decorations(false)
            .with_transparent(true)
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("why148 client", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
