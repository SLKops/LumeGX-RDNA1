// LumeGX Vista — UI only. Keep the beta's play, tools and settings implementations.
use egui::{Pos2, ViewportCommand as VC};
const CORAL: Color32 = Color32::from_rgb(255, 111, 89);
const PINK: Color32 = Color32::from_rgb(252, 38, 103);
const GOLD: Color32 = Color32::from_rgb(255, 178, 98);
fn area(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
fn face(name: &str, size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(name.into()))
}
fn white(alpha: u8) -> Color32 {
    Color32::from_white_alpha(alpha)
}
fn shade(alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(14, 11, 24, alpha)
}
fn linear(p: &egui::Painter, r: Rect, a: Color32, b: Color32, down: bool) {
    let mut m = egui::Mesh::default();
    for (pt, col) in [
        (r.left_top(), a),
        (r.right_top(), if down { a } else { b }),
        (r.right_bottom(), b),
        (r.left_bottom(), if down { b } else { a }),
    ] {
        m.colored_vertex(pt, col);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    p.add(m);
}
fn hit(ui: &egui::Ui, r: Rect, id: impl std::hash::Hash + std::fmt::Debug) -> egui::Response {
    ui.interact(r, ui.scope_id().with(id), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}
fn txt(p: &egui::Painter, pt: Pos2, s: &str, f: FontId, col: Color32) -> Rect {
    p.text(pt, Align2::LEFT_CENTER, s, f, col)
}
fn center(p: &egui::Painter, pt: Pos2, s: &str, f: FontId, col: Color32) {
    p.text(pt, Align2::CENTER_CENTER, s, f, col);
}
fn mark(p: &egui::Painter, pt: Pos2, rad: f32) {
    for i in 0..32 {
        if matches!(i, 15 | 19 | 23 | 24 | 28 | 29) {
            continue;
        }
        let k = (i as f32 + 0.5) / 32.;
        let len = (1. - (2. * k - 1.).powi(2)).sqrt() * rad;
        let y = pt.y - rad + 2. * rad * k;
        p.rect_filled(
            area(pt.x - len, y - rad / 32., 2. * len, rad / 16. + 0.4),
            0.,
            Color32::from_rgb(255, (195. - 175. * k) as u8, (72. + 78. * k) as u8),
        );
    }
}
fn gradient_btn(p: &egui::Painter, r: Rect, a: Color32, b: Color32) {
    let center = r.shrink2(vec2(9., 0.));
    p.rect_filled(area(r.left(), r.top(), 18., r.height()), 9., a);
    p.rect_filled(area(r.right() - 18., r.top(), 18., r.height()), 9., b);
    linear(p, center, a, b, false);
}
impl App {
    fn tr(&self, es: &'static str, pt: &'static str, en: &'static str) -> &'static str {
        match self.lang {
            Lang::Es => es,
            Lang::Pt => pt,
            Lang::En => en,
        }
    }
    fn artwork(&mut self, ui: &egui::Ui) -> egui::TextureId {
        self.scene
            .get_or_insert_with(|| {
                let im = image::load_from_memory(include_bytes!("../assets/coast.png"))
                    .expect("embedded artwork")
                    .into_rgba8();
                ui.ctx().load_texture(
                    "coast",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [im.width() as usize, im.height() as usize],
                        im.as_raw(),
                    ),
                    egui::TextureOptions::LINEAR,
                )
            })
            .id()
    }
    fn topbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let r = ui.max_rect();
        let p = ui.painter();
        let cy = r.center().y;
        let l = r.left();
        let w = r.width();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let drag = ui.interact(r, ui.scope_id().with("drag"), Sense::click_and_drag());
        if drag.drag_started() && !ctx.input(|i| i.pointer.press_origin().is_some_and(|o| o.y < 5.))
        {
            ctx.send_viewport_cmd(VC::StartDrag);
        }
        if drag.double_clicked() {
            ctx.send_viewport_cmd(VC::Maximized(!maximized));
        }
        mark(p, pos2(l + 36., cy), 16.);
        let end = txt(
            p,
            pos2(l + 59., cy - 1.),
            "LUME",
            face("italic", if w < 990. { 20. } else { 23. }),
            c::WHITE,
        );
        txt(
            p,
            end.right_center(),
            "GX",
            face("italic", if w < 990. { 20. } else { 23. }),
            CORAL,
        );
        if hit(ui, area(l + 13., cy - 21., 138., 42.), "brand").clicked() {
            self.page = 6;
        }
        let names = ["Español", "Português (Brasil)", "English"];
        let langs = [Lang::Es, Lang::Pt, Lang::En];
        let codes = ["es", "pt-BR", "en"];
        let n = langs.iter().position(|v| *v == self.lang).unwrap_or(0);
        let right = r.right() - 117.;
        let lang_width = if w >= 1110. && self.lang == Lang::Pt {
            163.
        } else if w >= 1040. && self.lang != Lang::Pt {
            119.
        } else {
            82.
        };
        let lang = area(right - lang_width, cy - 16., lang_width - 7., 32.);
        let res = hit(ui, lang, "language").on_hover_text(self.t("lang_tip"));
        if res.hovered() {
            p.rect_filled(lang, 6., c::FIELD);
        }
        center(
            p,
            pos2(lang.left() + 14., cy),
            "\u{e774}",
            icon(11.),
            c::SUB,
        );
        let label = if lang_width > 100. {
            names[n]
        } else {
            ["ES", "BR", "EN"][n]
        };
        txt(p, pos2(lang.left() + 29., cy), label, strong(), c::TEXT);
        center(
            p,
            pos2(lang.right() - 11., cy),
            "\u{e70d}",
            icon(7.),
            c::SUB,
        );
        egui::Popup::menu(&res).width(180.).show(|ui| {
            ui.set_min_width(170.);
            for (j, name) in names.iter().enumerate() {
                if ui
                    .selectable_label(n == j, RichText::new(*name).font(body()))
                    .clicked()
                {
                    self.lang = langs[j];
                    if let Err(e) = std::fs::write(self.root.dir.join("LumeVista.lang"), codes[j]) {
                        self.say(e.to_string(), Kind::Warning);
                    }
                    ui.close();
                    ctx.request_repaint();
                }
            }
        });
        let labels = [
            self.tr("Inicio", "Início", "Home"),
            self.t("tab_game"),
            self.t("tab_display"),
            self.t("tab_quality"),
            self.t("tab_controls"),
            self.t("tab_advanced"),
            self.t("tab_tools"),
            self.tr("Comunidad", "Comunidade", "Community"),
        ];
        let size = if w < 970. {
            11.6
        } else if w < 1110. {
            13.
        } else {
            14.
        };
        let font = face("semibold", size);
        let widths = labels.map(|name| {
            p.layout_no_wrap(name.into(), font.clone(), c::WHITE)
                .size()
                .x
        });
        let mut x = l + if w < 990. { 174. } else { 185. };
        let interval = ((lang.left() - x - 14. - widths.iter().sum::<f32>()) / 7.).clamp(4., 27.);
        for (i, name) in labels.iter().enumerate() {
            let page = if i == 7 { 7 } else { (i + 6) % 7 };
            let active = page == self.page;
            let rect = area(
                x - interval * 0.4,
                r.top() + 3.,
                widths[i] + interval * 0.8,
                r.height() - 6.,
            );
            let mut hint = format!("Ctrl+{i}");
            if let Some(kind) = self.highlights.tab(page) {
                kind.dot(p, pos2(x + widths[i] - 2., cy - 14.));
                hint.push_str(self.tr("  ·  Hay novedades", "  ·  Há novidades", "  ·  What's new"));
            }
            let nav = hit(ui, rect, ("nav", i)).on_hover_text(hint);
            if nav.clicked() {
                self.page = page;
            }
            txt(
                p,
                pos2(x, cy),
                name,
                font.clone(),
                if active || nav.hovered() {
                    c::WHITE
                } else {
                    c::SUB
                },
            );
            if active {
                linear(
                    p,
                    area(x - 1., r.bottom() - 3., widths[i] + 2., 3.),
                    PINK,
                    CORAL,
                    false,
                );
            }
            x += widths[i] + interval;
        }
        p.vline(right + 1., cy - 10.0..=cy + 10., Stroke::new(1., c::LINE));
        for (i, (glyph, action)) in [
            ("\u{e921}", VC::Minimized(true)),
            (
                if maximized { "\u{e923}" } else { "\u{e922}" },
                VC::Maximized(!maximized),
            ),
            ("\u{e8bb}", VC::Close),
        ]
        .into_iter()
        .enumerate()
        {
            let cell = area(right + 5. + 35. * i as f32, cy - 16., 33., 32.);
            let h = hit(ui, cell, ("window", i));
            if h.hovered() {
                p.rect_filled(cell, 6., if i == 2 { c::ACCENT } else { c::FIELD });
            }
            center(p, cell.center(), glyph, icon(8.), c::TEXT);
            if h.clicked() && (i!=2||!self.updating()) {
                ctx.send_viewport_cmd(action);
            }
        }
    }
    fn play_cta(&mut self, ui: &egui::Ui, r: Rect) {
        let p = ui.painter();
        let enabled = self.root.layer.is_some() && self.task.is_none() && self.share_rx.is_none();
        let response = hit(ui, r, "play").on_hover_text(self.t("play_tip"));
        let hovered = response.hovered() && enabled;
        let (a, b) = if !enabled {
            (c::OFF, c::OFF)
        } else if response.is_pointer_button_down_on() {
            (c::ACCENT_DOWN, c::ACCENT)
        } else if hovered {
            (c::ACCENT_HOVER, Color32::from_rgb(255, 148, 74))
        } else {
            (PINK, Color32::from_rgb(255, 103, 54))
        };
        if enabled {
            for j in 1..=5 {
                p.rect_filled(
                    r.expand(j as f32 * 2.),
                    9. + j as f32 * 2.,
                    Color32::from_rgba_unmultiplied(255, 46, 87, if hovered { 10 } else { 5 }),
                );
            }
        }
        gradient_btn(p, r, a, b);
        let title = self.t("play").to_uppercase();
        let f = face("cond", 20.);
        let x = r.center().x
            - (p.layout_no_wrap(title.clone(), f.clone(), c::WHITE)
                .size()
                .x
                + 28.)
                / 2.;
        let y = r.center().y;
        p.add(egui::Shape::convex_polygon(
            vec![pos2(x, y - 8.), pos2(x + 13., y), pos2(x, y + 8.)],
            c::WHITE,
            Stroke::NONE,
        ));
        txt(p, pos2(x + 26., y - 1.), &title, f, c::WHITE);
        if enabled && response.clicked() {
            self.play(ui.ctx(), 0);
        }
    }
    fn bottom(&mut self, ui: &mut egui::Ui) {
        let r = ui.max_rect();
        let p = ui.painter();
        let cy = r.center().y;
        p.hline(r.x_range(), r.top(), Stroke::new(1., c::LINE));
        let gpu = self
            .hw
            .as_ref()
            .map(|h| format!("{}   ·   {:.0} GB", h.gpu, h.vram_gb))
            .unwrap_or_else(|| self.t("reco_wait").into());
        center(p, pos2(r.left() + 34., cy), "\u{e950}", icon(12.), c::SUB);
        let g = txt(p, pos2(r.left() + 52., cy), &gpu, strong(), c::SUB);
        let label = self.t("close_on_play");
        let text = p.text(
            pos2(r.right() - 30., cy),
            Align2::RIGHT_CENTER,
            label,
            body(),
            c::SUB,
        );
        let sw = area(text.left() - 47., cy - 9., 36., 18.);
        let close = hit(
            ui,
            Rect::from_min_max(sw.left_top(), text.right_bottom()).expand(4.),
            "close_after_play",
        );
        let mut on = self.s.on("close_on_play");
        if close.clicked() {
            on = !on;
            self.s.set("close_on_play", if on { "on" } else { "off" });
        }
        p.rect_filled(sw, 9., if on { c::ACCENT } else { c::OFF });
        p.circle_filled(
            pos2(if on { sw.right() - 9. } else { sw.left() + 9. }, cy),
            6.,
            c::WHITE,
        );
        let vista_update = self.hub.vista.candidate(false).filter(|r| r.newer(update::VISTA));
        let (info, col) = match (&self.check, vista_update) {
            (Check::New(rel), _) => (fmt(self.t("upd_banner"), &[&rel.version_text()]), CORAL),
            (_, Some(rel)) => (format!("Vista  ·  {}",fmt(self.t("upd_banner"), &[&rel.version_text()])), CORAL),
            _ => (format!("LumeGX  v{}", self.root.version), c::SUB),
        };
        let tw = p.layout_no_wrap(info.clone(), strong(), col).size().x;
        if sw.left() - g.right() > tw + 52. {
            p.vline(
                g.right() + 17.,
                cy - 8.0..=cy + 8.,
                Stroke::new(1., c::FIELD_LINE),
            );
            let t = txt(p, pos2(g.right() + 34., cy), &info, strong(), col);
            if hit(ui, t.expand(6.), "ver")
                .on_hover_text(self.t("t_update"))
                .clicked()
            {
                self.page = 5; self.hub.jump=true;
            }
        }
    }
    fn quick(
        &mut self,
        ui: &egui::Ui,
        r: Rect,
        key: &str,
        label: &str,
        glyph: &str,
        tone: Color32,
    ) {
        let p = ui.painter();
        let h = hit(ui, r, ("quick", key));
        let pop = egui::Popup::menu(&h).width(r.width().max(230.));
        let on = h.hovered() || pop.is_open();
        p.rect_filled(r, 10., if on { c::FIELD } else { c::CARD });
        p.rect_stroke(
            r,
            10.,
            Stroke::new(1., if on { tone } else { c::CARD_LINE }),
            StrokeKind::Inside,
        );
        let pad = if r.width() > 227. { 19. } else { 12. };
        let left = r.left() + pad;
        txt(p, pos2(left, r.center().y - 14.), glyph, icon(11.), tone);
        txt(
            p,
            pos2(left + 23., r.center().y - 14.),
            &label.to_uppercase(),
            face("head", 11.5),
            c::SUB,
        );
        let raw = self.s.get(key);
        let value = self.label_of(key, raw);
        let shown = value.split(" (").next().unwrap_or(&value);
        let size = if shown.len() > 19 || r.width() < 218. {
            14.5
        } else {
            18.
        };
        txt(
            p,
            pos2(left, r.center().y + 12.),
            shown,
            face("head", size),
            c::WHITE,
        );
        center(
            p,
            pos2(r.right() - pad - 1., r.center().y + 11.),
            "\u{e70d}",
            icon(8.5),
            c::SUB,
        );
        let (choices, labels) = self.choices(key);
        pop.show(|ui| {
            ui.set_min_width((r.width() - 16.).max(216.));
            for (v, name) in choices.iter().zip(labels.iter()) {
                if ui
                    .selectable_label(self.s.get(key) == v, RichText::new(name).font(body()))
                    .clicked()
                {
                    self.s.set(key, v.clone());
                    ui.close();
                    ui.ctx().request_repaint();
                }
            }
        });
    }
    fn home(&mut self, ui: &egui::Ui) {
        let t = self.artwork(ui);
        let r = ui.max_rect();
        let w = r.width();
        let inset = (w * 0.045).clamp(34., 92.);
        let quick_h = (r.height() * 0.247).clamp(130., 178.);
        let hero = area(r.left(), r.top(), w, r.height() - quick_h);
        let h = hero.height();
        let l = hero.left() + inset;
        let p = ui.painter().with_clip_rect(hero);
        let iw = (w * 0.92).max(h * 1.778).min(w);
        let ih = (iw * 0.5625).min(h * 1.36);
        let art = area(r.right() - iw, r.top() - (ih - h) * 0.46, iw, ih);
        p.image(t, art, area(0., 0., 1., 1.), c::WHITE);
        p.rect_filled(area(r.left(), r.top(), w * 0.16, h), 0., shade(255));
        linear(
            &p,
            area(r.left() + w * 0.16, r.top(), w * 0.38, h),
            shade(255),
            shade(0),
            false,
        );
        linear(
            &p,
            area(r.left(), hero.bottom() - h * 0.27, w, h * 0.27),
            shade(0),
            c::PAGE,
            true,
        );
        let scale = (h / 460.).clamp(0.68, 1.35).min(w / 1060.);
        let y = hero.center().y - 155. * scale;
        let ok = self.ok();
        let col = if ok { c::GOOD } else { GOLD };
        p.circle_filled(pos2(l + 5., y), 8., col.gamma_multiply(0.14));
        p.circle_filled(pos2(l + 5., y), 4., col);
        let status = txt(
            &p,
            pos2(l + 19., y),
            &self.t(if ok { "ready" } else { "missing" }).to_uppercase(),
            face("head", 12.5),
            c::TEXT,
        );
        if hit(ui, status.expand(5.), "status")
            .on_hover_text(self.t("grp_status"))
            .clicked()
        {
            self.page = 0;
        }
        let f = face("poster", 81. * scale);
        txt(
            &p,
            pos2(l - 2., y + 65. * scale),
            "GRAND THEFT",
            f.clone(),
            c::WHITE,
        );
        let second = txt(
            &p,
            pos2(l - 2., y + 147. * scale),
            "AUTO",
            f.clone(),
            c::WHITE,
        );
        let vi = pos2(second.right() + 14. * scale, second.center().y);
        let gradient =
            |k: f32| Color32::from_rgb(255, (145. - 112. * k) as u8, (68. + 49. * k) as u8);
        for i in 0..28 {
            let k = i as f32 / 28.;
            let stripe = area(
                vi.x - 5.,
                vi.y + (k - 0.5) * 100. * scale,
                135. * scale,
                100. * scale / 28. + 0.2,
            );
            txt(&p.with_clip_rect(stripe), vi, "VI", f.clone(), gradient(k));
        }
        let sub = self.tr("EDICIÓN RDNA 1", "EDIÇÃO RDNA 1", "RDNA 1 EDITION");
        let subtitle = format!(
            "{}    /    {}",
            sub,
            self.root.version.replace("-beta.", "  BETA ")
        );
        txt(
            &p,
            pos2(l + 1., y + 209. * scale),
            &subtitle,
            face("head", 13.),
            Color32::from_rgb(218, 201, 224),
        );
        let b = area(
            l,
            y + 257. * scale,
            220. * scale.max(0.85),
            54. * scale.max(0.85),
        );
        self.play_cta(ui, b);
        let folder = area(b.right() + 15., b.top(), b.height(), b.height());
        let access = hit(ui, folder, "folder").on_hover_text(self.tr(
            "Abrir carpeta del port",
            "Abrir pasta do port",
            "Open port folder",
        ));
        p.rect_filled(folder, 10., white(if access.hovered() { 46 } else { 21 }));
        p.rect_stroke(folder, 10., Stroke::new(1., white(54)), StrokeKind::Inside);
        center(&p, folder.center(), "\u{e8b7}", icon(15.), c::WHITE);
        if access.clicked() {
            paths::open(&self.root.dir.display().to_string());
        }
        let p = ui.painter();
        let top = hero.bottom() + 14.;
        let heading = self.tr("AJUSTES RÁPIDOS", "AJUSTES RÁPIDOS", "QUICK SETTINGS");
        p.rect_filled(area(l, top - 7., 3., 15.), 1., PINK);
        txt(p, pos2(l + 13., top), heading, face("head", 13.5), c::WHITE);
        let all = self.tr("Todos los ajustes", "Todos os ajustes", "All settings");
        let lab = p.text(
            pos2(r.right() - inset - 21., top),
            Align2::RIGHT_CENTER,
            all,
            face("semibold", 13.),
            c::SUB,
        );
        center(
            p,
            pos2(r.right() - inset - 6., top + 1.),
            "\u{e72a}",
            icon(10.),
            CORAL,
        );
        if hit(ui, lab.expand2(vec2(22., 7.)), "all").clicked() {
            self.page = 0;
        }
        let cw = (w - 2. * inset - 42.) / 4.;
        let items = [
            (
                "console",
                self.t("console"),
                "\u{e7fc}",
                Color32::from_rgb(255, 87, 134),
            ),
            (
                "resolution",
                self.t("resolution"),
                "\u{e7f4}",
                Color32::from_rgb(255, 156, 93),
            ),
            (
                "upscaler",
                self.tr("Reescalado", "Upscaling", "Upscaling"),
                "\u{e740}",
                Color32::from_rgb(183, 141, 255),
            ),
            (
                "frame_rate",
                self.tr("Límite de FPS", "Limite de FPS", "FPS limit"),
                "\u{e9d9}",
                Color32::from_rgb(94, 206, 246),
            ),
        ];
        for (i, (k, name, gl, col)) in items.into_iter().enumerate() {
            self.quick(
                ui,
                area(l + i as f32 * (cw + 14.), top + 26., cw, quick_h - 62.),
                k,
                name,
                gl,
                col,
            );
        }
    }
    fn shell(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let outer = ui.max_rect();
        let w = outer.width();
        if !ctx.input(|i| i.viewport().maximized.unwrap_or(false))
            && let Some(pt) = ctx.pointer_hover_pos()
        {
            use egui::{CursorIcon as Cur, ResizeDirection as Dir};
            let dx = if pt.x < outer.left() + 5. {
                -1
            } else if pt.x > outer.right() - 5. {
                1
            } else {
                0
            };
            let dy = if pt.y < outer.top() + 5. {
                -1
            } else if pt.y > outer.bottom() - 5. {
                1
            } else {
                0
            };
            if let Some((dir, cur)) = match (dx, dy) {
                (-1, -1) => Some((Dir::NorthWest, Cur::ResizeNwSe)),
                (1, 1) => Some((Dir::SouthEast, Cur::ResizeNwSe)),
                (1, -1) => Some((Dir::NorthEast, Cur::ResizeNeSw)),
                (-1, 1) => Some((Dir::SouthWest, Cur::ResizeNeSw)),
                (0, -1) => Some((Dir::North, Cur::ResizeVertical)),
                (0, 1) => Some((Dir::South, Cur::ResizeVertical)),
                (-1, 0) => Some((Dir::West, Cur::ResizeHorizontal)),
                (1, 0) => Some((Dir::East, Cur::ResizeHorizontal)),
                _ => None,
            } {
                ctx.set_cursor_icon(cur);
                if ctx.input(|i| i.pointer.primary_pressed()) {
                    ctx.send_viewport_cmd(VC::BeginResize(dir));
                }
            }
        }
        egui::Panel::top("vista_header")
            .show_separator_line(false)
            .exact_size(64.)
            .frame(egui::Frame::new().fill(c::BASE))
            .show(ui, |ui| self.topbar(ui, ctx));
        egui::Panel::bottom("vista_status")
            .show_separator_line(false)
            .exact_size(50.)
            .frame(egui::Frame::new().fill(c::BASE))
            .show(ui, |ui| self.bottom(ui));
        if self.page == 7 {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(c::PAGE))
                .show(ui, |ui| self.news(ui));
        } else if self.page == 6 {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(c::PAGE))
                .show(ui, |ui| self.home(ui));
        } else {
            egui::Panel::left("vista_district")
                .show_separator_line(false)
                .exact_size((w * 0.345).clamp(282., 560.))
                .resizable(false)
                .frame(egui::Frame::new().fill(c::BASE))
                .show(ui, |ui| self.side(ui));
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(c::PAGE))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("settings", self.page))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Frame::new()
                                .inner_margin(egui::Margin::symmetric(26, 17))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    match self.page {
                                        0 => self.page_game(ui),
                                        1 => self.page_display(ui),
                                        2 => self.page_quality(ui),
                                        3 => self.page_controls(ui),
                                        4 => self.page_advanced(ui),
                                        _ => self.page_tools(ui),
                                    }
                                });
                        });
                });
        }
    }
}


