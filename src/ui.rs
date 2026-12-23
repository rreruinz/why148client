use crate::{
    discord, gfx,
    gfx::Backdrop,
    site,
    site::{Access, Profile},
    store,
};
use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align2, Color32, CursorIcon, FontFamily, FontId, Pos2, Rect,
    ResizeDirection, Sense, Shape, Stroke, TextFormat, TextureHandle, Ui, ViewportCommand,
};
use std::{
    collections::HashMap,
    io::Read,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    time::Duration,
};

const BG: Color32 = Color32::from_rgb(18, 18, 21);
const MUTED: Color32 = Color32::from_rgb(178, 178, 188);
const GREEN: Color32 = Color32::from_rgb(74, 222, 128);
const AMBER: Color32 = Color32::from_rgb(235, 180, 80);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
const OFF: Color32 = Color32::from_rgb(78, 78, 86);
const SIDE: f32 = 232.0;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Home,
    Account,
}

enum Msg {
    Discord(Option<discord::User>),
    Avatar(String, egui::ColorImage),
    // the number says which login/session a message belongs to; old ones are ignored
    Code(u32, String),
    SignedIn(u32, String),
    Failed(u32, String),
    Access(u32, Access),
    Profile(u32, Profile),
}

enum Login {
    Out,
    Starting,
    Waiting(String),
    In { id: String, days: Option<u64>, access: Option<Access> },
}

pub struct App {
    tab: Tab,
    switched_at: f64,
    login: Login,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    round: u32,
    cancel: Arc<AtomicBool>,
    discord: Option<discord::User>,
    profile: Option<Profile>,
    avatars: HashMap<String, TextureHandle>,
    logo: TextureHandle,
    bg: Backdrop,
    error: String,
    bold: FontFamily,
    looked: bool,
    denied: bool,
    entered: bool,
}

/// Downloads a Discord profile picture and hands it to the window.
fn fetch_avatar(send: &dyn Fn(Msg), id: &str, hash: Option<&str>) {
    let Some(hash) = hash else { return };
    let safe = |s: &str| s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !safe(id) || !safe(hash) {
        return;
    }
    let url = format!("https://cdn.discordapp.com/avatars/{id}/{hash}.png?size=128");
    let Ok(res) = ureq::get(&url).timeout(Duration::from_secs(12)).call() else { return };
    let mut bytes = Vec::new();
    if res.into_reader().take(2 << 20).read_to_end(&mut bytes).is_ok() {
        if let Some(img) = gfx::png(&bytes) {
            send(Msg::Avatar(id.to_string(), img));
        }
    }
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let bold = load_fonts(ctx);
        ctx.set_theme(egui::Theme::Dark);
        let logo = gfx::png(include_bytes!("../assets/logo.png")).expect("bundled logo");
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            tab: Tab::Home,
            switched_at: 0.0,
            login: Login::Out,
            tx,
            rx,
            round: 0,
            cancel: Arc::default(),
            discord: None,
            profile: None,
            avatars: HashMap::new(),
            logo: ctx.load_texture("logo", logo, egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))),
            bg: Backdrop::new(ctx),
            error: String::new(),
            bold,
            looked: false,
            denied: false,
            entered: false,
        };
        app.detect(ctx);
        app
    }

    /// Ask the Discord app on this PC who is logged in.
    fn detect(&mut self, ctx: &egui::Context) {
        self.looked = false;
        self.spawn(ctx, |send, _| {
            let user = discord::current_user();
            send(Msg::Discord(user.clone()));
            if let Some(u) = user {
                fetch_avatar(send, &u.id, u.avatar.as_deref());
            }
        });
    }

    fn is_detected(&self, session: &str) -> bool {
        self.discord.as_ref().map_or(true, |u| site::user_id(session).as_deref() == Some(u.id.as_str()))
    }

    /// Runs by itself: use the saved session, or verify the detected account.
    fn verify(&mut self, ctx: &egui::Context) {
        self.denied = false;
        self.error.clear();
        match store::load() {
            Some(session) if self.is_detected(&session) => self.open_session(ctx, session),
            _ if self.discord.is_some() => self.start_login(ctx),
            _ => self.login = Login::Out,
        }
    }

    /// Background work, so the window never freezes.
    fn spawn(&self, ctx: &egui::Context, job: impl FnOnce(&dyn Fn(Msg), &AtomicBool) + Send + 'static) {
        let (tx, ctx, cancel) = (self.tx.clone(), ctx.clone(), self.cancel.clone());
        std::thread::spawn(move || {
            let send = move |m| {
                let _ = tx.send(m);
                ctx.request_repaint();
            };
            job(&send, &cancel);
        });
    }

    /// Stops whatever login or session check is running.
    fn reset(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::default();
        self.round += 1;
    }

    fn start_login(&mut self, ctx: &egui::Context) {
        self.reset();
        self.error.clear();
        self.login = Login::Starting;
        let round = self.round;
        self.spawn(ctx, move |send, cancel| {
            let result = site::start().and_then(|p| {
                send(Msg::Code(round, p.code.clone()));
                if !cancel.load(Ordering::Relaxed) {
                    let _ = open::that(site::approve_url(&p.code));
                }
                site::wait(&p, cancel)
            });
            send(match result {
                Ok(s) => Msg::SignedIn(round, s),
                Err(e) => Msg::Failed(round, e),
            });
        });
    }

    /// Signs in with a saved session and keeps checking the whitelist while the app is open.
    fn open_session(&mut self, ctx: &egui::Context, session: String) {
        self.reset();
        let Some(id) = site::user_id(&session) else {
            store::delete();
            return;
        };
        self.login = Login::In { id, days: site::days_left(&session), access: None };
        let round = self.round;
        let (s, c) = (session.clone(), self.cancel.clone());
        self.spawn(ctx, move |send, _| {
            if let Some(p) = site::profile(&s) {
                if c.load(Ordering::Relaxed) {
                    return;
                }
                let (id, hash) = (p.id.clone(), p.avatar.clone());
                send(Msg::Profile(round, p));
                fetch_avatar(send, &id, hash.as_deref());
            }
        });
        self.spawn(ctx, move |send, cancel| loop {
            let access = site::check(&session);
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let wait = if access == Access::Offline { 15 } else { 180 };
            send(Msg::Access(round, access));
            for _ in 0..wait * 2 {
                std::thread::sleep(Duration::from_millis(500));
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
            }
        });
    }

    fn sign_out(&mut self) {
        self.reset();
        store::delete();
        self.profile = None;
        self.entered = false;
        self.tab = Tab::Home;
        self.login = Login::Out;
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Discord(u) => {
                    self.discord = u;
                    self.looked = true;
                    self.verify(ctx);
                }
                Msg::Avatar(id, img) => {
                    let t = ctx.load_texture(&id, img, egui::TextureOptions::LINEAR);
                    self.avatars.insert(id, t);
                }
                Msg::Code(r, code) if r == self.round => self.login = Login::Waiting(code),
                Msg::SignedIn(r, session) if r == self.round => {
                    if self.is_detected(&session) {
                        store::save(&session);
                        self.open_session(ctx, session);
                    } else {
                        self.login = Login::Out;
                        self.error = "Your browser is signed in to a different Discord account.".into();
                    }
                }
                Msg::Failed(r, e) if r == self.round => {
                    self.denied = e.contains("not whitelisted");
                    self.error = if self.denied { String::new() } else { e };
                    self.login = Login::Out;
                }
                Msg::Profile(r, p) if r == self.round => self.profile = Some(p),
                Msg::Access(r, access) if r == self.round => {
                    if access == Access::Denied {
                        self.sign_out();
                        self.denied = true;
                    } else if let Login::In { access: a, .. } = &mut self.login {
                        *a = Some(access);
                    }
                }
                _ => {}
            }
        }
    }

    /// (display name, username, id) of whoever the sidebar should show.
    fn who(&self) -> Option<(String, String, String)> {
        let local = |u: &discord::User| {
            let display = u.global_name.clone().unwrap_or_else(|| u.username.clone());
            (display, u.username.clone(), u.id.clone())
        };
        match &self.login {
            Login::In { id, .. } => Some(match (&self.profile, &self.discord) {
                (Some(p), _) => (p.display.clone(), p.username.clone(), p.id.clone()),
                (None, Some(u)) if &u.id == id => local(u),
                _ => ("Discord user".into(), String::new(), id.clone()),
            }),
            _ => self.discord.as_ref().map(local),
        }
    }

    fn status(&self) -> (&'static str, Color32) {
        match &self.login {
            Login::In { access, .. } => match access {
                None => ("Checking access...", MUTED),
                Some(Access::Ok) => ("Whitelisted", GREEN),
                Some(Access::Maintenance) => ("Website maintenance", AMBER),
                Some(_) => ("Offline, retrying", AMBER),
            },
            _ => ("Not signed in", MUTED),
        }
    }

    fn font(&self, size: f32) -> FontId {
        FontId::new(size, self.bold.clone())
    }

    fn open_tab(&mut self, ctx: &egui::Context, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.switched_at = ctx.input(|i| i.time);
        }
    }

    // ------------------------------------------------------------------ window chrome

    fn window_controls(&self, ui: &mut Ui, area: Rect) {
        let ctx = ui.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

        // drag anywhere along the top to move, double click to maximize
        let strip = Rect::from_min_size(area.min, vec2(area.width(), 52.0));
        let drag = ui.interact(strip, ui.id().with("drag"), Sense::click_and_drag());
        if drag.double_clicked() {
            ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
        } else if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        for i in 0..3 {
            let rect = Rect::from_min_size(pos2(area.right() - 44.0 * (3 - i) as f32, area.top()), vec2(44.0, 36.0));
            let resp = ui.interact(rect, ui.id().with(("win", i)), Sense::click());
            let hover = ctx.animate_bool_with_time(resp.id, resp.hovered(), 0.15);
            let tint = if i == 2 { Color32::from_rgb(220, 60, 50) } else { Color32::from_gray(120) };
            ui.painter().rect_filled(rect, 0.0, tint.gamma_multiply(hover * 0.8));
            let (c, p) = (rect.center(), ui.painter());
            let line = Stroke::new(1.3_f32, Color32::from_gray(230));
            match i {
                0 => {
                    p.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], line);
                }
                1 => {
                    p.rect_stroke(Rect::from_center_size(c, vec2(9.0, 9.0)), 2.0, line, egui::StrokeKind::Middle);
                }
                _ => {
                    p.line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], line);
                    p.line_segment([c + vec2(-4.5, 4.5), c + vec2(4.5, -4.5)], line);
                }
            }
            if resp.clicked() {
                ctx.send_viewport_cmd(match i {
                    0 => ViewportCommand::Minimized(true),
                    1 => ViewportCommand::Maximized(!maximized),
                    _ => ViewportCommand::Close,
                });
            }
        }
    }

    /// A borderless window has no resize edges, so add them back.
    fn resize_edges(&self, ui: &mut Ui, area: Rect) {
        use ResizeDirection::*;
        const E: f32 = 6.0;
        let (l, r, t, b) = (area.left(), area.right(), area.top(), area.bottom());
        let edge = |x0, y0, x1, y1| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
        let zones = [
            (edge(l, t + E, l + E, b - E), West, CursorIcon::ResizeHorizontal),
            (edge(r - E, t + E, r, b - E), East, CursorIcon::ResizeHorizontal),
            (edge(l + E, b - E, r - E, b), South, CursorIcon::ResizeVertical),
            (edge(l + E, t, r - E, t + E), North, CursorIcon::ResizeVertical),
            (edge(l, b - E, l + E, b), SouthWest, CursorIcon::ResizeNeSw),
            (edge(r - E * 2.0, b - E * 2.0, r, b), SouthEast, CursorIcon::ResizeNwSe),
        ];
        for (i, (rect, direction, cursor)) in zones.into_iter().enumerate() {
            let resp = ui.interact(rect, ui.id().with(("edge", i)), Sense::drag()).on_hover_cursor(cursor);
            if resp.drag_started() {
                ui.ctx().send_viewport_cmd(ViewportCommand::BeginResize(direction));
            }
        }
    }

    // ------------------------------------------------------------------ sidebar

    fn sidebar(&mut self, ui: &mut Ui, area: Rect) {
        let ctx = ui.ctx().clone();
        let side = Rect::from_min_max(area.min, pos2(area.left() + SIDE, area.bottom()));
        ui.painter().rect_filled(side, 0.0, Color32::from_rgba_unmultiplied(16, 16, 19, 225));
        ui.painter().vline(side.right(), side.y_range(), Stroke::new(1.0_f32, Color32::from_white_alpha(16)));

        // logo
        let size = self.logo.size_vec2();
        let size = size * ((side.width() - 56.0) / size.x);
        let logo = Rect::from_center_size(pos2(side.center().x, side.top() + 46.0), size);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(self.logo.id(), logo, uv, Color32::WHITE);

        // tabs, with a highlight that slides between them
        let row = |i: usize| Rect::from_min_size(pos2(side.left() + 14.0, side.top() + 96.0 + 52.0 * i as f32), vec2(side.width() - 28.0, 44.0));
        let tabs = [(Tab::Home, "Home"), (Tab::Account, "Account")];
        let target = tabs.iter().position(|(t, _)| *t == self.tab).unwrap_or(0);
        let offset = 52.0 * target as f32;
        let y = ctx.animate_value_with_time(egui::Id::new("tab-slide"), offset, 0.18);
        ui.painter().rect_filled(row(0).translate(vec2(0.0, y)), 0.0, Color32::from_white_alpha(20));

        for (i, (tab, name)) in tabs.into_iter().enumerate() {
            let rect = row(i);
            let resp = ui.interact(rect, ui.id().with(name), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            let hover = ctx.animate_bool_with_time(resp.id, resp.hovered(), 0.18);
            let active = self.tab == tab;
            if !active {
                ui.painter().rect_filled(rect, 0.0, Color32::from_white_alpha((hover * 9.0) as u8));
            }
            let color = if active || resp.hovered() { Color32::WHITE } else { MUTED };
            let icon = pos2(rect.left() + 24.0, rect.center().y);
            draw_icon(ui, tab, icon, color);
            ui.painter().text(icon + vec2(22.0, 0.0), Align2::LEFT_CENTER, name, self.font(15.0), color);
            if resp.clicked() {
                self.open_tab(&ctx, tab);
            }
        }

        // your Discord account, pinned to the bottom (click for the Account tab)
        let card = Rect::from_min_max(pos2(side.left() + 10.0, side.bottom() - 76.0), side.max - vec2(10.0, 10.0));
        let resp = ui.interact(card, ui.id().with("me"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let hover = ctx.animate_bool_with_time(resp.id, resp.hovered(), 0.18);
        gfx::panel(ui.painter(), card, 0.0, hover);
        let pic = Rect::from_center_size(pos2(card.left() + 32.0, card.center().y), vec2(42.0, 42.0));
        let (display, username, id) = self.who().unwrap_or(("Guest".into(), String::new(), String::new()));
        gfx::avatar(ui.painter(), pic, self.avatars.get(&id), &display);
        let (status, color) = self.status();
        ui.painter().rect_filled(Rect::from_center_size(pic.right_bottom(), vec2(13.0, 13.0)), 0.0, BG);
        ui.painter().rect_filled(Rect::from_center_size(pic.right_bottom(), vec2(9.0, 9.0)), 0.0, color);
        let text = ui.painter().with_clip_rect(card.shrink2(vec2(10.0, 0.0)));
        let x = pic.right() + 11.0;
        text.text(pos2(x, card.center().y - 9.0), Align2::LEFT_CENTER, &display, self.font(14.0), Color32::WHITE);
        let second = if username.is_empty() { status.to_string() } else { format!("@{username}") };
        text.text(pos2(x, card.center().y + 10.0), Align2::LEFT_CENTER, second, FontId::proportional(12.0), MUTED);
        if resp.clicked() {
            self.open_tab(&ctx, Tab::Account);
        }
    }

    // ------------------------------------------------------------------ pages

    fn title(&self, ui: &mut Ui, text: &str, size: f32) {
        let mut job = LayoutJob::default();
        let count = text.chars().count().max(1) as f32;
        for (i, c) in text.chars().enumerate() {
            let t = ((i as f32 / count - 0.4) / 0.6).clamp(0.0, 1.0);
            let shade = (255.0 - 100.0 * t) as u8;
            job.append(c.encode_utf8(&mut [0; 4]), 0.0, TextFormat::simple(self.font(size), Color32::from_gray(shade)));
        }
        ui.label(job);
    }

    fn button(&self, ui: &mut Ui, text: &str, primary: bool) -> bool {
        let ink = if primary { BG } else { Color32::WHITE };
        let galley = ui.painter().layout_no_wrap(text.to_owned(), self.font(15.0), ink);
        let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 52.0, 46.0), Sense::click());
        let hover = ui.ctx().animate_bool_with_time(resp.id, resp.hovered(), 0.18);
        let fill = if primary {
            Color32::from_gray(255 - (hover * 30.0) as u8)
        } else {
            Color32::from_gray(38 + (hover * 16.0) as u8)
        };
        ui.painter().rect_filled(rect, 0.0, fill);
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, ink);
        resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
    }

    /// A flat square button that fills the given space.
    fn block(&self, ui: &Ui, rect: Rect, text: &str, primary: bool) -> bool {
        let resp = ui.interact(rect, ui.id().with(text), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let (fill, ink) = match (primary, resp.hovered()) {
            (true, false) => (Color32::from_gray(232), BG),
            (true, true) => (Color32::WHITE, BG),
            (false, false) => (Color32::from_gray(36), Color32::WHITE),
            (false, true) => (Color32::from_gray(56), Color32::WHITE),
        };
        ui.painter().rect_filled(rect, 0.0, fill);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, self.font(15.0), ink);
        resp.clicked()
    }

    /// The login window. Only whitelisted accounts get past it.
    fn gate(&mut self, ui: &mut Ui, area: Rect) {
        let ctx = ui.ctx().clone();
        let card = Rect::from_center_size(area.center() + vec2(0.0, 10.0), vec2(780.0, 390.0));
        let name = self.discord.as_ref().map(|u| u.username.clone())
            .or_else(|| self.profile.as_ref().map(|p| p.username.clone()));
        let id = self.who().map(|w| w.2).unwrap_or_default();

        // the three steps: (label, value, colour)
        let account = match (self.looked, &self.discord) {
            (false, _) => ("Looking", AMBER),
            (true, Some(_)) => ("Detected", GREEN),
            (true, None) => ("Open Discord", RED),
        };
        let mut code = None;
        let verify = match &self.login {
            Login::Starting => ("Contacting website".to_string(), AMBER),
            Login::Waiting(c) => {
                code = Some(c.clone());
                (format!("Approve code {c}"), AMBER)
            }
            Login::In { .. } => ("Verified".into(), GREEN),
            Login::Out if self.denied => ("Verified".into(), GREEN),
            Login::Out => ("Not verified".into(), OFF),
        };
        let access = match &self.login {
            _ if self.denied => ("Not whitelisted", RED),
            Login::In { access: Some(Access::Ok), .. } => ("Whitelisted", GREEN),
            Login::In { .. } => self.status(),
            _ => ("Waiting", OFF),
        };

        let p = ui.painter();
        p.rect_filled(card, 0.0, Color32::from_rgba_unmultiplied(14, 14, 17, 245));
        p.rect_stroke(card, 0.0, Stroke::new(2.0_f32, Color32::from_gray(62)), egui::StrokeKind::Outside);

        // header bar
        let head = Rect::from_min_size(card.min, vec2(card.width(), 58.0));
        p.rect_filled(head, 0.0, Color32::from_gray(28));
        p.rect_filled(Rect::from_min_size(head.left_bottom(), vec2(card.width(), 2.0)), 0.0, Color32::from_gray(200));
        let size = self.logo.size_vec2();
        let logo = Rect::from_min_size(head.min + vec2(20.0, 17.0), size * (24.0 / size.y));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        p.image(self.logo.id(), logo, uv, Color32::WHITE);
        let version = concat!("Client ", env!("CARGO_PKG_VERSION"));
        p.text(head.right_center() - vec2(20.0, 0.0), Align2::RIGHT_CENTER, version, self.font(13.0), MUTED);

        // left column: your account
        let left = Rect::from_min_max(pos2(card.left(), head.bottom() + 2.0), pos2(card.left() + 250.0, card.bottom()));
        p.rect_filled(left, 0.0, Color32::from_gray(21));
        let pic = Rect::from_min_size(pos2(left.center().x - 70.0, left.top() + 40.0), vec2(140.0, 140.0));
        gfx::avatar(p, pic, self.avatars.get(&id), name.as_deref().unwrap_or("?"));
        let clip = p.with_clip_rect(left.shrink(10.0));
        let x = left.center().x;
        let shown = name.as_deref().unwrap_or("No account");
        clip.text(pos2(x, pic.bottom() + 30.0), Align2::CENTER_CENTER, shown, self.font(19.0), Color32::WHITE);
        clip.text(pos2(x, pic.bottom() + 54.0), Align2::CENTER_CENTER, &id, FontId::monospace(12.0), MUTED);

        // right column: welcome and steps
        let (l, r) = (left.right() + 24.0, card.right() - 24.0);
        let welcome = match &name {
            Some(n) => format!("Welcome {n}, to why148 client"),
            None => "Welcome to why148 client".into(),
        };
        let title = p.layout(welcome, self.font(21.0), Color32::WHITE, r - l);
        p.galley(pos2(l, head.bottom() + 24.0), title, Color32::WHITE);

        let steps = [
            ("Discord account", account.0.to_string(), account.1),
            ("Verification", verify.0, verify.1),
            ("Whitelist", access.0.to_string(), access.1),
        ];
        for (i, (label, value, color)) in steps.into_iter().enumerate() {
            let row = Rect::from_min_size(pos2(l, head.bottom() + 90.0 + 50.0 * i as f32), vec2(r - l, 44.0));
            p.rect_filled(row, 0.0, Color32::from_gray(28));
            p.rect_filled(Rect::from_min_size(row.min, vec2(5.0, row.height())), 0.0, color);
            p.text(row.left_center() + vec2(20.0, 0.0), Align2::LEFT_CENTER, label, self.font(14.0), Color32::WHITE);
            let ink = if color == OFF { MUTED } else { color };
            p.text(row.right_center() - vec2(14.0, 0.0), Align2::RIGHT_CENTER, value, self.font(14.0), ink);
        }
        p.with_clip_rect(card).text(pos2(l, card.bottom() - 82.0), Align2::LEFT_CENTER, &self.error, FontId::proportional(12.0), AMBER);

        // bottom: whatever you can do right now
        let full = Rect::from_min_max(pos2(l, card.bottom() - 68.0), pos2(r, card.bottom() - 20.0));
        let half = vec2((full.width() - 8.0) / 2.0, full.height());
        let first = Rect::from_min_size(full.min, half);
        let second = Rect::from_min_size(pos2(first.right() + 8.0, full.top()), half);
        let ready = matches!(self.login, Login::In { access: Some(Access::Ok), .. });
        let (mut enter, mut retry) = (false, false);
        if ready {
            enter = self.block(ui, full, "Enter client", true) || ctx.input(|i| i.key_pressed(egui::Key::Enter));
        } else if let Some(code) = code {
            if self.block(ui, first, "Open browser again", true) {
                let _ = open::that(site::approve_url(&code));
            }
            if self.block(ui, second, "Copy Discord command", false) {
                ctx.copy_text(format!("/connect code:{code}"));
            }
        } else if self.denied {
            retry = self.block(ui, first, "Check again", true);
            if self.block(ui, second, "Copy my ID", false) {
                ctx.copy_text(id.clone());
            }
        } else if self.looked && matches!(self.login, Login::Out) {
            retry = self.block(ui, full, "Try again", true);
        } else {
            // blocky loading bar
            let lit = (ctx.input(|i| i.time) * 14.0) as usize % 24;
            let w = full.width() / 24.0;
            for i in 0..24 {
                let cell = Rect::from_min_size(pos2(full.left() + w * i as f32, full.center().y - 7.0), vec2(w - 3.0, 14.0));
                let near = (lit + 24 - i) % 24 < 5;
                ui.painter().rect_filled(cell, 0.0, if near { Color32::from_gray(220) } else { Color32::from_gray(38) });
            }
        }

        if enter {
            self.entered = true;
            self.switched_at = ctx.input(|i| i.time);
        }
        if retry {
            if self.discord.is_some() {
                self.verify(&ctx);
            } else {
                self.detect(&ctx);
            }
        }
    }

    fn home(&mut self, ui: &mut Ui) {
        let name = self.who().map(|w| w.0).unwrap_or_default();
        self.title(ui, "Best Private Client", 54.0);
        ui.label(egui::RichText::new(format!("Welcome back, {name}.")).size(17.0).color(MUTED));
        let (status, color) = self.status();
        ui.colored_label(color, status);
        ui.add_space(20.0);
        if matches!(self.login, Login::In { access: Some(Access::Ok), .. }) && self.button(ui, "Open dashboard", true) {
            let _ = open::that(format!("{}/api/logs", site::URL));
        }
    }

    fn account(&mut self, ui: &mut Ui) {
        self.title(ui, "Account", 40.0);
        ui.add_space(14.0);
        let width = ui.available_width().min(500.0);
        let (card, _) = ui.allocate_exact_size(vec2(width, 236.0), Sense::hover());
        gfx::panel(ui.painter(), card, 0.0, 0.0);

        let (display, username, id) = self.who().unwrap_or(("Not signed in".into(), String::new(), String::new()));
        let pic = Rect::from_min_size(card.min + vec2(24.0, 24.0), vec2(88.0, 88.0));
        gfx::avatar(ui.painter(), pic, self.avatars.get(&id), &display);
        let p = ui.painter().with_clip_rect(card.shrink(12.0));
        let x = pic.right() + 20.0;
        p.text(pos2(x, pic.top() + 20.0), Align2::LEFT_CENTER, &display, self.font(24.0), Color32::WHITE);
        if !username.is_empty() {
            p.text(pos2(x, pic.top() + 47.0), Align2::LEFT_CENTER, format!("@{username}"), FontId::proportional(15.0), MUTED);
        }
        let (status, color) = self.status();
        p.rect_filled(Rect::from_center_size(pos2(x + 4.0, pic.top() + 72.0), vec2(8.0, 8.0)), 0.0, color);
        p.text(pos2(x + 15.0, pic.top() + 72.0), Align2::LEFT_CENTER, status, self.font(13.0), color);
        p.hline(card.left() + 24.0..=card.right() - 24.0, card.top() + 132.0, Stroke::new(1.0_f32, Color32::from_white_alpha(24)));

        let row = |y: f32, label: &str, value: String| {
            p.text(pos2(card.left() + 24.0, y), Align2::LEFT_CENTER, label, FontId::proportional(13.0), MUTED);
            p.text(pos2(card.right() - 24.0, y), Align2::RIGHT_CENTER, value, self.font(13.0), Color32::WHITE);
        };
        let days = match &self.login {
            Login::In { days: Some(d), .. } => format!("{d} days left"),
            _ => "-".into(),
        };
        row(card.top() + 160.0, "Discord ID", if id.is_empty() { "-".into() } else { id.clone() });
        row(card.top() + 188.0, "Login", days);
        row(card.top() + 216.0, "Client version", env!("CARGO_PKG_VERSION").into());

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if self.button(ui, "Copy ID", true) {
                ui.ctx().copy_text(id.clone());
            }
            if self.button(ui, "Sign out", false) {
                self.sign_out();
            }
        });
    }
}

fn draw_icon(ui: &Ui, tab: Tab, c: Pos2, color: Color32) {
    let line = Stroke::new(1.6_f32, color);
    let p = ui.painter();
    match tab {
        Tab::Home => {
            let points = [(-7.0, -1.0), (0.0, -7.0), (7.0, -1.0), (7.0, 7.0), (-7.0, 7.0)];
            p.add(Shape::closed_line(points.map(|(x, y)| c + vec2(x, y)).to_vec(), line));
        }
        Tab::Account => {
            p.circle_stroke(c + vec2(0.0, -3.5), 3.5, line);
            let points = [(-7.0, 7.5), (-5.0, 3.5), (0.0, 2.0), (5.0, 3.5), (7.0, 7.5)];
            p.add(Shape::line(points.map(|(x, y)| c + vec2(x, y)).to_vec(), line));
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.poll(ctx);
        // animate at 30 fps, and only while the window is in use
        let (time, focused) = ctx.input(|i| (i.time, i.focused));
        if focused {
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(BG))
            .show(ctx, |ui| {
                let area = ui.max_rect();
                self.bg.draw(ui.painter(), area, time as f32);
                self.window_controls(ui, area);
                if !self.entered {
                    self.gate(ui, area);
                    self.resize_edges(ui, area);
                    return;
                }
                self.sidebar(ui, area);

                let t = ease(((time - self.switched_at) / 0.4) as f32);
                if t < 1.0 {
                    ctx.request_repaint();
                }
                let body = Rect::from_min_max(
                    pos2(area.left() + SIDE + 48.0, area.top() + 90.0 + (1.0 - t) * 18.0),
                    area.max - vec2(28.0, 16.0),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                    ui.set_opacity(t);
                    ui.spacing_mut().item_spacing = vec2(12.0, 10.0);
                    match self.tab {
                        Tab::Home => self.home(ui),
                        Tab::Account => self.account(ui),
                    }
                    if !self.error.is_empty() {
                        ui.add_space(10.0);
                        ui.colored_label(AMBER, &self.error);
                    }
                });
                self.resize_edges(ui, area);
            });
    }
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
