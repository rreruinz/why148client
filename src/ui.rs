use crate::{account, account::Account, auth, auth::User};
use eframe::egui::{
    self, epaint::Mesh, pos2, text::LayoutJob, vec2, Align2, Color32, CursorIcon, FontFamily,
    FontId, Pos2, Rect, Sense, Shape, Stroke, TextFormat, Ui,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
    Arc,
};

const BG: Color32 = Color32::from_rgb(20, 20, 23);
const MUTED: Color32 = Color32::from_rgb(170, 170, 178);
const GREEN: Color32 = Color32::from_rgb(74, 222, 128);
const AMBER: Color32 = Color32::from_rgb(230, 175, 75);

enum Msg {
    Found(User),
    Browser,
    Done(Result<User, String>),
}

enum Screen {
    Welcome,
    Checking,
    Confirm(User),
    Browser,
    Home(Account),
}

pub struct App {
    screen: Screen,
    rx: Option<Receiver<Msg>>,
    cancel: Arc<AtomicBool>,
    error: String,
    bold: FontFamily,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let bold = load_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        Self {
            screen: account::load().map_or(Screen::Welcome, Screen::Home),
            rx: None,
            cancel: Arc::default(),
            error: String::new(),
            bold,
        }
    }

    /// Runs the login on a background thread so the window never freezes.
    fn login(&mut self, ctx: &egui::Context, try_app: bool) {
        if !auth::client_id_ok() {
            self.error = "Setup needed: add your Discord Application ID (see README).".into();
            return;
        }
        self.error.clear();
        self.screen = if try_app { Screen::Checking } else { Screen::Browser };
        self.cancel = Arc::default();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let (cancel, ctx) = (self.cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            let send = |m| {
                let _ = tx.send(m);
                ctx.request_repaint();
            };
            if try_app {
                if let Some(user) = auth::from_discord_app() {
                    return send(Msg::Found(user));
                }
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                send(Msg::Browser);
            }
            send(Msg::Done(auth::from_browser(&cancel)));
        });
    }

    fn cancel_login(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.rx = None;
        self.screen = Screen::Welcome;
    }

    fn create_account(&mut self, user: User, verified: bool) {
        // Have a server? Register the user there. Only trust IDs your server
        // checked with Discord itself: anything sent by a client can be faked.
        let acc = Account { user, verified };
        if let Err(e) = account::save(&acc) {
            self.error = format!("Could not save your account: {e}");
        }
        self.screen = Screen::Home(acc);
    }

    fn poll(&mut self) {
        while let Some(msg) = self.rx.as_ref().and_then(|r| r.try_recv().ok()) {
            match msg {
                Msg::Found(user) => self.screen = Screen::Confirm(user),
                Msg::Browser => self.screen = Screen::Browser,
                Msg::Done(Ok(user)) => self.create_account(user, true),
                Msg::Done(Err(e)) => {
                    self.error = e;
                    self.screen = Screen::Welcome;
                }
            }
        }
    }

    fn font(&self, size: f32) -> FontId {
        FontId::new(size, self.bold.clone())
    }

    fn header(&self, ui: &Ui, area: Rect) {
        let p = ui.painter();
        let o = area.min + vec2(40.0, 34.0);
        let points = [(0.0, 0.0), (6.0, 14.0), (13.0, 2.0), (20.0, 14.0), (27.0, 0.0)];
        p.add(Shape::line(
            points.iter().map(|&(x, y)| o + vec2(x, y)).collect(),
            Stroke::new(4.0_f32, Color32::from_gray(210)),
        ));
        let why = p.text(o + vec2(36.0, 7.0), Align2::LEFT_CENTER, "why", self.font(19.0), Color32::WHITE);
        p.text(why.right_center(), Align2::LEFT_CENTER, "148", self.font(19.0), Color32::from_gray(140));

        let chip = Rect::from_center_size(pos2(area.center().x, o.y + 7.0), vec2(140.0, 34.0));
        p.rect_filled(chip, 17.0, Color32::from_rgba_unmultiplied(30, 30, 34, 235));
        p.circle_filled(chip.left_center() + vec2(20.0, 0.0), 4.0, GREEN);
        p.text(chip.left_center() + vec2(33.0, 0.0), Align2::LEFT_CENTER, "This is in Beta", self.font(13.0), Color32::WHITE);
    }

    fn title(&self, ui: &mut Ui, text: &str, size: f32) {
        let mut job = LayoutJob::default();
        let count = text.chars().count().max(1) as f32;
        for (i, c) in text.chars().enumerate() {
            let t = ((i as f32 / count - 0.4) / 0.6).clamp(0.0, 1.0);
            let shade = (255.0 - 110.0 * t) as u8;
            let format = TextFormat::simple(self.font(size), Color32::from_gray(shade));
            job.append(c.encode_utf8(&mut [0; 4]), 0.0, format);
        }
        ui.label(job);
    }

    fn button(&self, ui: &mut Ui, text: &str, primary: bool) -> bool {
        let font = self.font(15.0);
        let ink = if primary { BG } else { Color32::WHITE };
        let galley = ui.painter().layout_no_wrap(text.to_owned(), font, ink);
        let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 52.0, 46.0), Sense::click());
        let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.15);
        let (from, to) = if primary { (255, 220) } else { (38, 56) };
        let fill = Color32::from_gray((from as f32 + (to - from) as f32 * hover) as u8);
        ui.painter().rect_filled(rect, 23.0, fill);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
        resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
    }

    fn content(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let text = |ui: &mut Ui, s: &str| ui.label(egui::RichText::new(s).size(18.0).color(MUTED));
        match &self.screen {
            Screen::Welcome => {
                self.title(ui, "Best Private Client", 68.0);
                text(ui, "Why148 is a private client made by @why148 on discord, he will only accept you");
                ui.add_space(22.0);
                if self.button(ui, "Login with Discord", true) {
                    self.login(&ctx, true);
                }
            }
            Screen::Checking => {
                self.title(ui, "One sec", 60.0);
                text(ui, "Looking for your Discord app...");
                ui.add_space(18.0);
                ui.add(egui::Spinner::new().size(28.0).color(Color32::WHITE));
                ui.add_space(18.0);
                if self.button(ui, "Cancel", false) {
                    self.cancel_login();
                }
            }
            Screen::Confirm(user) => {
                let user = user.clone();
                self.title(ui, "Is this you?", 60.0);
                text(ui, &format!("{}  (@{})", user.display_name(), user.username));
                ui.add_space(22.0);
                ui.horizontal(|ui| {
                    if self.button(ui, "Yes, create my account", true) {
                        self.create_account(user.clone(), false);
                    }
                    if self.button(ui, "Use web login", false) {
                        self.login(&ctx, false);
                    }
                });
            }
            Screen::Browser => {
                self.title(ui, "Check your browser", 52.0);
                text(ui, "Press Authorize on the Discord page, then come back here.");
                ui.add_space(18.0);
                ui.add(egui::Spinner::new().size(28.0).color(Color32::WHITE));
                ui.add_space(18.0);
                if self.button(ui, "Cancel", false) {
                    self.cancel_login();
                }
            }
            Screen::Home(acc) => {
                let acc = acc.clone();
                self.title(ui, "Welcome", 64.0);
                text(ui, &format!("{}  (@{})", acc.user.display_name(), acc.user.username));
                text(ui, &format!("Discord ID: {}", acc.user.id));
                let (note, color) = if acc.verified {
                    ("Verified with Discord", GREEN)
                } else {
                    ("Detected from your Discord app", AMBER)
                };
                ui.colored_label(color, note);
                ui.add_space(22.0);
                ui.horizontal(|ui| {
                    if self.button(ui, "Copy ID", true) {
                        ui.ctx().copy_text(acc.user.id.clone());
                    }
                    if !acc.verified && self.button(ui, "Verify", false) {
                        self.login(&ctx, false);
                    }
                    if self.button(ui, "Sign out", false) {
                        account::delete();
                        self.screen = Screen::Welcome;
                    }
                });
            }
        }
        if !self.error.is_empty() {
            ui.add_space(14.0);
            ui.colored_label(AMBER, &self.error);
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll();
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                let area = ui.max_rect();
                ribbons(ui, area);
                self.header(ui, area);
                let left = (area.width() * 0.09).max(48.0);
                let body = Rect::from_min_max(
                    pos2(area.left() + left, area.top() + area.height() * 0.32),
                    area.max - vec2(24.0, 24.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 10.0);
                    self.content(ui);
                });
            });
    }
}

/// The silver curved bands from the website, drawn as cheap gradient meshes.
fn ribbons(ui: &Ui, area: Rect) {
    let at = |x: f32, y: f32| area.min + vec2(x * area.width(), y * area.height());
    let curve = |c: [(f32, f32); 3], t: f32| -> Pos2 {
        let [a, b, d] = c.map(|(x, y)| at(x, y).to_vec2());
        (a * (1.0 - t).powi(2) + b * 2.0 * t * (1.0 - t) + d * t * t).to_pos2()
    };
    let band = |left: [(f32, f32); 3], right: [(f32, f32); 3], light: f32| {
        const STEPS: u32 = 48;
        let mut mesh = Mesh::default();
        for i in 0..=STEPS {
            let t = i as f32 / STEPS as f32;
            // brightest about a third of the way down, fading into the background
            let glow = (1.0 - (t - 0.3).abs() * 1.5).clamp(0.0, 1.0);
            let shade = |k: f32| {
                let v = |base: f32| (base + (light * k - base) * glow) as u8;
                Color32::from_rgb(v(22.0), v(22.0), v(25.0))
            };
            mesh.colored_vertex(curve(left, t), shade(1.0));
            mesh.colored_vertex(curve(right, t), shade(0.6));
            if i > 0 {
                let v = i * 2;
                mesh.add_triangle(v - 2, v - 1, v);
                mesh.add_triangle(v - 1, v + 1, v);
            }
        }
        ui.painter().add(Shape::mesh(mesh));
        for edge in [left, right] {
            let line = (0..=STEPS).map(|i| curve(edge, i as f32 / STEPS as f32)).collect();
            let color = Color32::from_white_alpha(18);
            ui.painter().add(Shape::line(line, Stroke::new(1.0_f32, color)));
        }
    };
    band([(0.52, 0.0), (0.74, 0.35), (0.82, 1.0)], [(0.63, 0.0), (0.70, 0.35), (0.88, 1.0)], 150.0);
    band([(0.68, 0.0), (0.72, 0.4), (0.92, 1.0)], [(0.71, 0.0), (0.90, 0.35), (1.04, 1.0)], 160.0);
    band([(0.82, 0.0), (0.98, 0.3), (1.04, 0.8)], [(1.06, 0.0), (1.08, 0.3), (1.10, 0.8)], 135.0);
}

/// Use Segoe UI on Windows (matches the website); fall back to the built-in font.
fn load_fonts(ctx: &egui::Context) -> FontFamily {
    let mut fonts = egui::FontDefinitions::default();
    let bold = FontFamily::Name("bold".into());
    let mut bold_stack = fonts.families[&FontFamily::Proportional].clone();
    for (file, name) in [("segoeui.ttf", "ui"), ("segoeuib.ttf", "ui-bold")] {
        if let Ok(bytes) = std::fs::read(format!(r"C:\Windows\Fonts\{file}")) {
            fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(bytes)));
            if name == "ui" {
                let family = fonts.families.entry(FontFamily::Proportional).or_default();
                family.insert(0, name.into());
            } else {
                bold_stack.insert(0, name.into());
            }
        }
    }
    fonts.families.insert(bold.clone(), bold_stack);
    ctx.set_fonts(fonts);
    bold
}
