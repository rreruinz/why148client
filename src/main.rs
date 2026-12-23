#![windows_subsystem = "windows"]
mod discord;
mod scanner;

use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Pos2, Rect, RichText, Rounding, Sense, Shape, Stroke};
use scanner::{Event, Options};
use std::sync::{mpsc, Arc};

// Put your invite link here
const DISCORD_INVITE: &str = "";
// Application ID from discord.com/developers/applications
const DISCORD_APP_ID: &str = "";

const BG: Color32 = Color32::from_rgb(7, 7, 9);
const PANEL: Color32 = Color32::from_rgb(12, 12, 15);
const CARD: Color32 = Color32::from_rgb(17, 17, 21);
const EDGE: Color32 = Color32::from_rgb(36, 36, 43);
const SILVER: Color32 = Color32::from_rgb(222, 224, 230);
const MUTED: Color32 = Color32::from_rgb(110, 113, 124);
const GREEN: Color32 = Color32::from_rgb(143, 196, 164);

#[derive(PartialEq, Clone, Copy)]
enum Tab { Home, Discord, Roblox }

#[derive(Clone, Copy)]
enum Icon { Home, Chat, Search, Min, Max, Close }

// Icons drawn by hand on a 16x16 grid
fn icon(p: &egui::Painter, c: Pos2, kind: Icon, color: Color32) {
    let s = Stroke::new(1.5_f32, color);
    let at = |x: f32, y: f32| pos2(c.x + x - 8.0, c.y + y - 8.0);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), s));
    };
    match kind {
        Icon::Home => {
            line(&[(2.0, 7.5), (8.0, 2.0), (14.0, 7.5)]);
            line(&[(4.0, 7.0), (4.0, 14.0), (12.0, 14.0), (12.0, 7.0)]);
        }
        Icon::Chat => line(&[(2.0, 3.0), (14.0, 3.0), (14.0, 11.0), (7.0, 11.0), (3.0, 14.0), (4.0, 11.0), (2.0, 11.0), (2.0, 3.0)]),
        Icon::Search => {
            p.circle_stroke(at(7.0, 7.0), 4.5, s);
            line(&[(10.5, 10.5), (14.0, 14.0)]);
        }
        Icon::Min => line(&[(3.0, 8.0), (13.0, 8.0)]),
        Icon::Max => line(&[(4.0, 4.0), (12.0, 4.0), (12.0, 12.0), (4.0, 12.0), (4.0, 4.0)]),
        Icon::Close => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
    }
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
}

fn texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> egui::TextureHandle {
    let img = image::load_from_memory(bytes).expect("logo").to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, &img);
    ctx.load_texture(name, color, egui::TextureOptions::LINEAR)
}

fn logo(ui: &mut egui::Ui, tex: &egui::TextureHandle, width: f32) {
    let s = tex.size_vec2();
    ui.add(egui::Image::new(tex).fit_to_exact_size(vec2(width, width * s.y / s.x)));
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
        cc.egui_ctx.style_mut(|s| {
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
        ui.painter().text(pos2(logo_rect.right() + 10.0, y), Align2::LEFT_CENTER, "WHY148", FontId::proportional(20.0), SILVER);

        // centred tabs with a sliding pill
        let tabs = [(Tab::Home, Icon::Home, "Home"), (Tab::Discord, Icon::Chat, "Discord"), (Tab::Roblox, Icon::Search, "Roblox")];
        let (w, left) = (104.0, r.center().x - 156.0);
        let index = tabs.iter().position(|t| t.0 == self.tab).unwrap_or(0);
        let x = ctx.animate_value_with_time(egui::Id::new("pill"), index as f32 * w, 0.22);
        let pill = Rect::from_min_size(pos2(left + x + 3.0, y - 17.0), vec2(w - 6.0, 34.0));
        ui.painter().rect(pill, 10.0, Color32::from_rgb(28, 28, 35), Stroke::new(1.0_f32, EDGE));
        for (n, (tab, kind, name)) in tabs.into_iter().enumerate() {
            let rect = Rect::from_min_size(pos2(left + n as f32 * w, y - 17.0), vec2(w, 34.0));
            let resp = ui.interact(rect, egui::Id::new(name), Sense::click());
            let lit = ctx.animate_bool(resp.id, resp.hovered() || self.tab == tab);
            let color = mix(MUTED, Color32::WHITE, lit);
            icon(ui.painter(), pos2(rect.left() + 22.0, y), kind, color);
            ui.painter().text(pos2(rect.left() + 38.0, y), Align2::LEFT_CENTER, name, FontId::proportional(14.0), color);
            if resp.clicked() {
                self.go(&ctx, tab);
            }
        }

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
        if let Some((_, _, Some(tex))) = &self.user {
            let rect = Rect::from_center_size(pos2(r.right() - 140.0, y), vec2(30.0, 30.0));
            egui::Image::new(tex).rounding(15.0).paint_at(ui, rect);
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

    fn home(&mut self, ui: &mut egui::Ui) {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            logo(ui, &self.mark, 210.0);
            ui.add_space(16.0);
            if let Some((name, id, tex)) = &self.user {
                if let Some(tex) = tex {
                    ui.add(egui::Image::new(tex).fit_to_exact_size(vec2(84.0, 84.0)).rounding(42.0));
                }
                ui.label(RichText::new(format!("Welcome, {name}")).size(24.0).strong());
                ui.colored_label(MUTED, id);
                if ui.button("Open username scanner").clicked() {
                    let ctx = ui.ctx().clone();
                    self.go(&ctx, Tab::Roblox);
                }
            } else if self.login.is_some() {
                ui.spinner();
                ui.colored_label(MUTED, "Looking for your Discord account");
            } else {
                ui.colored_label(MUTED, &self.login_error);
                if ui.button("Retry").clicked() {
                    self.login = Some(detect(ui.ctx()));
                }
            }
        });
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
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        self.poll_login(ctx);
        let bar = egui::Frame::none().fill(PANEL);
        egui::TopBottomPanel::top("bar").exact_height(60.0).frame(bar).show(ctx, |ui| self.title_bar(ui));
        let main = egui::Frame::none().fill(BG).inner_margin(28.0);
        egui::CentralPanel::default().frame(main).show(ctx, |ui| {
            // each page fades and rises in
            let t = ((ctx.input(|i| i.time) - self.switched) as f32 / 0.25).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - t).powi(3);
            if t < 1.0 {
                ctx.request_repaint();
            }
            ui.set_opacity(ease);
            ui.add_space(14.0 * (1.0 - ease));
            match self.tab {
                Tab::Home => self.home(ui),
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
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("why148 client", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
