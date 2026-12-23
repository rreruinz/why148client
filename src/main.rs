#![windows_subsystem = "windows"]
mod scanner;

use eframe::egui::{self, vec2, Color32, RichText, Rounding, Sense, Stroke};
use scanner::{Event, Options};
use std::sync::{mpsc, Arc};

// Put your invite link here
const DISCORD_INVITE: &str = "";

const BG: Color32 = Color32::from_rgb(22, 24, 29);
const PANEL: Color32 = Color32::from_rgb(28, 31, 37);
const CARD: Color32 = Color32::from_rgb(36, 40, 48);
const SILVER: Color32 = Color32::from_rgb(205, 209, 216);
const MUTED: Color32 = Color32::from_rgb(130, 136, 148);
const GREEN: Color32 = Color32::from_rgb(143, 196, 164);

#[derive(PartialEq, Clone, Copy)]
enum Tab { Home, Discord, Roblox }

struct App {
    tab: Tab,
    opts: Options,
    rx: Option<mpsc::Receiver<Event>>,
    found: Vec<String>,
    checked: usize,
    taken: usize,
    status: String,
    mark: egui::TextureHandle,
    wordmark: egui::TextureHandle,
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
    egui::Frame::none().fill(CARD).rounding(Rounding::same(10.0)).inner_margin(16.0).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

impl App {
    fn new(cc: &eframe::CreationContext) -> Self {
        let mut v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.override_text_color = Some(SILVER);
        v.extreme_bg_color = BG;
        v.selection.bg_fill = Color32::from_rgb(90, 98, 112);
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.rounding = Rounding::same(7.0);
        }
        v.widgets.inactive.weak_bg_fill = Color32::from_rgb(48, 53, 63);
        v.widgets.inactive.bg_fill = Color32::from_rgb(58, 63, 74);
        cc.egui_ctx.set_visuals(v);
        cc.egui_ctx.style_mut(|s| {
            s.spacing.item_spacing = vec2(10.0, 10.0);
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
            wordmark: texture(&cc.egui_ctx, "word", include_bytes!("../assets/wordmark.png")),
        }
    }

    fn title_bar(&self, ui: &mut egui::Ui) {
        let drag = ui.interact(ui.max_rect(), ui.id().with("drag"), Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        ui.horizontal_centered(|ui| {
            logo(ui, &self.mark, 30.0);
            ui.label(RichText::new("why148 client").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(egui::Button::new("✕").frame(false).min_size(vec2(32.0, 28.0))).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui.add(egui::Button::new("—").frame(false).min_size(vec2(32.0, 28.0))).clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            });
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
        let bar = egui::Frame::none().fill(PANEL).inner_margin(egui::Margin::symmetric(12.0, 0.0));
        egui::TopBottomPanel::top("bar").exact_height(42.0).frame(bar).show(ctx, |ui| self.title_bar(ui));
        let side = egui::Frame::none().fill(PANEL).inner_margin(12.0);
        egui::SidePanel::left("side").exact_width(170.0).resizable(false).frame(side).show(ctx, |ui| {
            for (tab, name) in [(Tab::Home, "Home"), (Tab::Discord, "Discord"), (Tab::Roblox, "Roblox")] {
                let item = egui::SelectableLabel::new(self.tab == tab, RichText::new(name).size(15.0));
                if ui.add_sized([ui.available_width(), 36.0], item).clicked() {
                    self.tab = tab;
                }
            }
        });
        let main = egui::Frame::none().fill(BG).inner_margin(24.0);
        egui::CentralPanel::default().frame(main).show(ctx, |ui| match self.tab {
            Tab::Home => {
                ui.add_space(70.0);
                ui.vertical_centered(|ui| {
                    logo(ui, &self.wordmark, 380.0);
                    ui.add_space(12.0);
                    ui.colored_label(MUTED, "Welcome back. Pick a tab to get started.");
                    ui.add_space(12.0);
                    if ui.button("Open username scanner").clicked() {
                        self.tab = Tab::Roblox;
                    }
                });
            }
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
        });
    }
}

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).expect("icon");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([860.0, 580.0])
            .with_resizable(false)
            .with_decorations(false)
            .with_icon(Arc::new(icon)),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("why148 client", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
