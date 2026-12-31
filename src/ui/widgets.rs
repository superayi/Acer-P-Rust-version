use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin,
    Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

// === VS Code Pitch-Black (OLED Dark) Workbench Palette ===
pub const BG_EDITOR: Color32 = Color32::from_rgb(5, 5, 7);
pub const BG_CHROME: Color32 = Color32::from_rgb(11, 11, 13);
pub const BG_PANEL: Color32 = Color32::from_rgb(17, 17, 20);
pub const BG_INPUT: Color32 = Color32::from_rgb(20, 20, 24);
pub const BG_HOVER: Color32 = Color32::from_rgb(28, 28, 34);
pub const BORDER_HAIRLINE: Color32 = Color32::from_rgb(32, 32, 38);
pub const BORDER_CONTROL: Color32 = Color32::from_rgb(46, 46, 54);

pub const VSCODE_BLUE: Color32 = Color32::from_rgb(0, 120, 212);
pub const VSCODE_BLUE_HOVER: Color32 = Color32::from_rgb(26, 140, 229);
pub const VSCODE_BLUE_BRIGHT: Color32 = Color32::from_rgb(55, 148, 255);
pub const VSCODE_BLUE_TINT: Color32 = Color32::from_rgb(13, 38, 62);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(228, 228, 234);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(154, 154, 166);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(104, 104, 116);

pub const STATUS_GREEN: Color32 = Color32::from_rgb(63, 185, 80);
pub const STATUS_YELLOW: Color32 = Color32::from_rgb(210, 153, 34);
pub const STATUS_ORANGE: Color32 = Color32::from_rgb(219, 109, 40);
pub const STATUS_RED: Color32 = Color32::from_rgb(248, 81, 73);
pub const CPU_COLOR: Color32 = Color32::from_rgb(55, 148, 255);
pub const GPU_COLOR: Color32 = Color32::from_rgb(248, 113, 113);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivityIcon {
    Performance,
    FanCurves,
    Keyboard,
    GameSync,
    System,
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::empty();

    let regular = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf")
        .or_else(|_| std::fs::read(r"C:\Windows\Fonts\arial.ttf"))
        .or_else(|_| std::fs::read(r"C:\Windows\Fonts\tahoma.ttf"));
    let bold = std::fs::read(r"C:\Windows\Fonts\segoeuib.ttf")
        .or_else(|_| std::fs::read(r"C:\Windows\Fonts\arialbd.ttf"));
    let mono = std::fs::read(r"C:\Windows\Fonts\consola.ttf");

    if let Ok(bytes) = regular {
        fonts
            .font_data
            .insert("segoe_ui".to_owned(), FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .push("segoe_ui".to_owned());
    }

    if let Ok(bytes) = bold {
        fonts
            .font_data
            .insert("segoe_ui_bold".to_owned(), FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(FontFamily::Name("bold".into()))
            .or_default()
            .push("segoe_ui_bold".to_owned());
    } else if fonts.font_data.contains_key("segoe_ui") {
        fonts
            .families
            .entry(FontFamily::Name("bold".into()))
            .or_default()
            .push("segoe_ui".to_owned());
    }

    if let Ok(bytes) = mono {
        fonts
            .font_data
            .insert("consolas".to_owned(), FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("consolas".to_owned());
    } else if fonts.font_data.contains_key("segoe_ui") {
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push("segoe_ui".to_owned());
    }

    ctx.set_fonts(fonts);
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn apply_vscode_theme(ctx: &egui::Context) {
    install_fonts(ctx);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(6.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.combo_height = 220.0;
    style.spacing.scroll = egui::style::ScrollStyle {
        bar_width: 6.0,
        floating: true,
        foreground_color: true,
        handle_min_length: 28.0,
        bar_inner_margin: 2.0,
        bar_outer_margin: 2.0,
        ..Default::default()
    };

    let mut v = egui::Visuals::dark();
    v.override_text_color = Some(TEXT_PRIMARY);
    v.window_fill = BG_CHROME;
    v.panel_fill = BG_EDITOR;
    v.extreme_bg_color = BG_INPUT;
    v.faint_bg_color = BG_PANEL;
    v.popup_shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(160),
    };
    v.window_shadow = v.popup_shadow;

    v.widgets.noninteractive.bg_fill = BG_CHROME;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_HAIRLINE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(4);

    v.widgets.inactive.bg_fill = BG_INPUT;
    v.widgets.inactive.weak_bg_fill = BG_INPUT;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_CONTROL);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.inactive.corner_radius = CornerRadius::same(4);

    v.widgets.hovered.bg_fill = BG_HOVER;
    v.widgets.hovered.weak_bg_fill = BG_HOVER;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, VSCODE_BLUE_BRIGHT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.hovered.corner_radius = CornerRadius::same(4);

    v.widgets.active.bg_fill = VSCODE_BLUE_TINT;
    v.widgets.active.weak_bg_fill = VSCODE_BLUE_TINT;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, VSCODE_BLUE_BRIGHT);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    v.widgets.active.corner_radius = CornerRadius::same(4);

    v.selection.bg_fill = VSCODE_BLUE_TINT;
    v.selection.stroke = Stroke::new(1.0_f32, VSCODE_BLUE_BRIGHT);
    v.window_corner_radius = CornerRadius::same(6);

    style.visuals = v;
    ctx.set_style(style);
}

/// Hairline 1px horizontal divider matching VS Code pane separators.
pub fn hairline_divider(ui: &mut Ui) {
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, BORDER_HAIRLINE);
    ui.add_space(6.0);
}

/// Clean VS Code section title.
pub fn section_title(ui: &mut Ui, title: &str) {
    ui.label(
        egui::RichText::new(title)
            .font(bold_font(11.0))
            .color(TEXT_SECONDARY),
    );
}

/// Flat panel box with crisp 1px VS Code hairline border.
pub fn panel_box<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(BG_CHROME)
        .stroke(Stroke::new(1.0_f32, BORDER_HAIRLINE))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

/// VS Code-style flat button (solid VS Code blue when active).
pub fn vscode_button(
    ui: &mut Ui,
    label: &str,
    active: bool,
    enabled: bool,
    width: f32,
) -> Response {
    let height = 28.0;
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(width, height),
        if enabled { Sense::click() } else { Sense::hover() },
    );

    let bg = if !enabled {
        Color32::from_rgb(14, 14, 17)
    } else if active {
        if resp.hovered() {
            VSCODE_BLUE_HOVER
        } else {
            VSCODE_BLUE
        }
    } else if resp.hovered() {
        BG_HOVER
    } else {
        BG_INPUT
    };

    let border = if !enabled {
        BORDER_HAIRLINE
    } else if active {
        VSCODE_BLUE_BRIGHT
    } else if resp.hovered() {
        Color32::from_rgb(66, 66, 78)
    } else {
        BORDER_CONTROL
    };

    let text_color = if !enabled {
        Color32::from_rgb(76, 76, 86)
    } else if active {
        Color32::WHITE
    } else {
        TEXT_PRIMARY
    };

    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(4),
        bg,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        if active {
            bold_font(12.0)
        } else {
            FontId::proportional(12.0)
        },
        text_color,
    );

    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    resp
}

/// Primary VS Code blue action button (like "Open Anyway").
pub fn vscode_primary_button(ui: &mut Ui, label: &str, enabled: bool, width: f32) -> Response {
    vscode_button(ui, label, true, enabled, width)
}

/// Crisp VS Code-style thin slider.
pub fn vscode_slider(
    ui: &mut Ui,
    value: &mut u8,
    min: u8,
    max: u8,
    enabled: bool,
    width: f32,
) -> Response {
    let height = 20.0;
    let (rect, mut resp) = ui.allocate_exact_size(
        Vec2::new(width, height),
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );

    let knob_r = 6.0;
    let track_left = rect.left() + knob_r;
    let track_right = rect.right() - knob_r;
    let track_w = (track_right - track_left).max(1.0);
    let cy = rect.center().y;

    if enabled
        && (resp.clicked() || resp.dragged())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let frac = ((pos.x - track_left) / track_w).clamp(0.0, 1.0);
        let next = (min as f32 + frac * (max - min) as f32).round() as u8;
        if next != *value {
            *value = next;
            resp.mark_changed();
        }
    }

    let frac = if max > min {
        ((*value - min) as f32 / (max - min) as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let knob_x = track_left + frac * track_w;

    let p = ui.painter();
    let track_h = 3.0;
    let track_rect = Rect::from_min_max(
        Pos2::new(track_left, cy - track_h * 0.5),
        Pos2::new(track_right, cy + track_h * 0.5),
    );
    p.rect_filled(track_rect, CornerRadius::same(2), Color32::from_rgb(38, 38, 46));

    let fill_color = if enabled {
        VSCODE_BLUE_BRIGHT
    } else {
        Color32::from_rgb(64, 64, 74)
    };
    let fill_rect = Rect::from_min_max(
        Pos2::new(track_left, cy - track_h * 0.5),
        Pos2::new(knob_x, cy + track_h * 0.5),
    );
    p.rect_filled(fill_rect, CornerRadius::same(2), fill_color);

    let knob_center = Pos2::new(knob_x, cy);
    if enabled && (resp.hovered() || resp.dragged()) {
        p.circle_filled(
            knob_center,
            knob_r + 3.5,
            Color32::from_rgba_unmultiplied(55, 148, 255, 45),
        );
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    p.circle_filled(
        knob_center,
        knob_r,
        if enabled { Color32::WHITE } else { TEXT_MUTED },
    );
    p.circle_stroke(knob_center, knob_r, Stroke::new(1.5_f32, fill_color));

    resp
}

/// Clean VS Code flat toggle switch.
pub fn vscode_toggle(ui: &mut Ui, checked: &mut bool, enabled: bool) -> Response {
    let desired = Vec2::new(38.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(
        desired,
        if enabled { Sense::click() } else { Sense::hover() },
    );

    if enabled && resp.clicked() {
        *checked = !*checked;
        resp.mark_changed();
    }

    let t = ui.ctx().animate_bool_with_time(resp.id, *checked, 0.12);

    let track_color = if !enabled {
        Color32::from_rgb(20, 20, 24)
    } else {
        lerp_color(Color32::from_rgb(30, 30, 36), VSCODE_BLUE, t)
    };
    let knob_color = if !enabled {
        Color32::from_rgb(72, 72, 82)
    } else {
        lerp_color(Color32::from_rgb(160, 160, 172), Color32::WHITE, t)
    };
    let border_color = if !enabled {
        BORDER_HAIRLINE
    } else if *checked {
        VSCODE_BLUE_BRIGHT
    } else if resp.hovered() {
        Color32::from_rgb(78, 78, 92)
    } else {
        BORDER_CONTROL
    };

    let p = ui.painter();
    let radius = rect.height() * 0.5;
    p.rect(
        rect,
        CornerRadius::same(radius as u8),
        track_color,
        Stroke::new(1.0_f32, border_color),
        StrokeKind::Inside,
    );

    let knob_r = radius - 3.0;
    let cx = egui::lerp((rect.left() + radius)..=(rect.right() - radius), t);
    p.circle_filled(Pos2::new(cx, rect.center().y), knob_r, knob_color);

    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    resp
}

/// VS Code Settings-style row: title + muted description on left, control on right.
pub fn setting_row(ui: &mut Ui, title: &str, description: &str, right_control: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(egui::RichText::new(title).font(bold_font(12.5)).color(TEXT_PRIMARY));
            ui.label(egui::RichText::new(description).size(11.0).color(TEXT_MUTED));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            right_control(ui);
        });
    });
}

/// Flat telemetry readout box matching VS Code monochrome aesthetic.
pub fn metric_box(
    ui: &mut Ui,
    width: f32,
    label: &str,
    temp: i32,
    rpm: i32,
    dot_color: Color32,
) {
    let desired = Vec2::new(width, 58.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    let p = ui.painter();

    p.rect(
        rect,
        CornerRadius::same(5),
        BG_CHROME,
        Stroke::new(1.0_f32, BORDER_HAIRLINE),
        StrokeKind::Inside,
    );

    // Tiny status dot + label top-left
    p.circle_filled(Pos2::new(rect.left() + 14.0, rect.top() + 14.0), 3.5, dot_color);
    p.text(
        Pos2::new(rect.left() + 23.0, rect.top() + 14.0),
        Align2::LEFT_CENTER,
        label,
        bold_font(10.5),
        TEXT_SECONDARY,
    );

    let temp_txt = if temp > 0 {
        format!("{temp}°C")
    } else {
        "--°C".into()
    };
    p.text(
        Pos2::new(rect.left() + 12.0, rect.bottom() - 10.0),
        Align2::LEFT_BOTTOM,
        temp_txt,
        bold_font(20.0),
        temp_color(temp),
    );

    let rpm_txt = if rpm > 0 {
        format!("{rpm} RPM")
    } else {
        "-- RPM".into()
    };
    p.text(
        Pos2::new(rect.right() - 12.0, rect.bottom() - 12.0),
        Align2::RIGHT_BOTTOM,
        rpm_txt,
        FontId::monospace(11.5),
        TEXT_SECONDARY,
    );
}

/// Activity Bar vertical icon button with VS Code 2px left active indicator.
pub fn activity_bar_button(
    ui: &mut Ui,
    icon: ActivityIcon,
    tooltip: &str,
    active: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(46.0, 44.0), Sense::click());
    let p = ui.painter();

    if active {
        // Left 2px bright white indicator bar (signature VS Code detail!)
        let bar = Rect::from_min_max(
            Pos2::new(rect.left(), rect.top() + 4.0),
            Pos2::new(rect.left() + 2.0, rect.bottom() - 4.0),
        );
        p.rect_filled(bar, 0.0, Color32::WHITE);
    }

    let color = if active {
        Color32::WHITE
    } else if resp.hovered() {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
    };

    draw_activity_icon(p, rect.center(), icon, color);

    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    resp.on_hover_text(tooltip)
}

fn draw_activity_icon(p: &egui::Painter, c: Pos2, icon: ActivityIcon, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    match icon {
        ActivityIcon::Performance => {
            // Speedometer arc + needle
            p.circle_stroke(c, 9.0, stroke);
            p.line_segment([c, Pos2::new(c.x + 5.0, c.y - 4.5)], stroke);
            p.circle_filled(c, 1.8, color);
        }
        ActivityIcon::FanCurves => {
            // Axes + curve polyline
            p.line_segment([Pos2::new(c.x - 8.5, c.y - 7.5), Pos2::new(c.x - 8.5, c.y + 8.0)], stroke);
            p.line_segment([Pos2::new(c.x - 8.5, c.y + 8.0), Pos2::new(c.x + 8.5, c.y + 8.0)], stroke);
            let pts = [
                Pos2::new(c.x - 6.0, c.y + 5.0),
                Pos2::new(c.x - 1.0, c.y + 2.0),
                Pos2::new(c.x + 3.0, c.y - 3.0),
                Pos2::new(c.x + 7.5, c.y - 6.5),
            ];
            for pair in pts.windows(2) {
                p.line_segment([pair[0], pair[1]], stroke);
            }
        }
        ActivityIcon::Keyboard => {
            // Minimal keyboard outline + keys
            let kb = Rect::from_center_size(c, Vec2::new(19.0, 13.0));
            p.rect_stroke(kb, CornerRadius::same(2), stroke, StrokeKind::Inside);
            for dx in [-5.5, -1.8, 1.8, 5.5] {
                p.circle_filled(Pos2::new(c.x + dx, c.y - 2.2), 1.1, color);
            }
            p.line_segment([Pos2::new(c.x - 5.0, c.y + 2.8), Pos2::new(c.x + 5.0, c.y + 2.8)], stroke);
        }
        ActivityIcon::GameSync => {
            // Minimalist gamepad / play-controller silhouette
            let body = Rect::from_center_size(c, Vec2::new(19.0, 12.0));
            p.rect_stroke(body, CornerRadius::same(5), stroke, StrokeKind::Inside);
            // D-pad left
            p.line_segment([Pos2::new(c.x - 6.0, c.y), Pos2::new(c.x - 2.0, c.y)], stroke);
            p.line_segment([Pos2::new(c.x - 4.0, c.y - 2.0), Pos2::new(c.x - 4.0, c.y + 2.0)], stroke);
            // Buttons right
            p.circle_filled(Pos2::new(c.x + 3.5, c.y - 1.5), 1.3, color);
            p.circle_filled(Pos2::new(c.x + 5.8, c.y + 1.2), 1.3, color);
        }
        ActivityIcon::System => {
            // 3 horizontal sliders icon (VS Code Settings style)
            for (dy, knob_dx) in [(-5.5, -2.5), (0.0, 3.5), (5.5, -1.0)] {
                let y = c.y + dy;
                p.line_segment([Pos2::new(c.x - 8.5, y), Pos2::new(c.x + 8.5, y)], stroke);
                p.circle_filled(Pos2::new(c.x + knob_dx, y), 2.3, color);
            }
        }
    }
}

pub fn color_swatch_button(ui: &mut Ui, rgb: [u8; 3], selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(22.0, 22.0), Sense::click());
    let fill = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
    let stroke = if selected {
        Stroke::new(2.0_f32, Color32::WHITE)
    } else if resp.hovered() {
        Stroke::new(1.5_f32, VSCODE_BLUE_BRIGHT)
    } else {
        Stroke::new(1.0_f32, BORDER_CONTROL)
    };
    ui.painter()
        .rect(rect, CornerRadius::same(3), fill, stroke, StrokeKind::Inside);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

pub fn temp_color(temp: i32) -> Color32 {
    match temp {
        ..=0 => TEXT_MUTED,
        1..55 => STATUS_GREEN,
        55..72 => STATUS_YELLOW,
        72..87 => STATUS_ORANGE,
        _ => STATUS_RED,
    }
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    Color32::from_rgb(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t) as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t) as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t) as u8,
    )
}
