use std::sync::mpsc::Sender;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::backend::{AppCommand, AppState};
use crate::hardware::fan_curve::{self, CurvePoint};
use crate::ui::widgets::{
    bold_font, panel_box, vscode_button, vscode_primary_button, BG_EDITOR, BORDER_HAIRLINE,
    CPU_COLOR, GPU_COLOR, STATUS_GREEN, STATUS_RED, TEXT_MUTED, TEXT_SECONDARY,
};

pub struct FanCurvePane {
    initialized: bool,
    cpu_points: Vec<CurvePoint>,
    gpu_points: Vec<CurvePoint>,
    dragging_cpu: Option<usize>,
    dragging_gpu: Option<usize>,
}

impl Default for FanCurvePane {
    fn default() -> Self {
        Self::new()
    }
}

impl FanCurvePane {
    pub fn new() -> Self {
        Self {
            initialized: false,
            cpu_points: fan_curve::default_curve(),
            gpu_points: fan_curve::default_curve(),
            dragging_cpu: None,
            dragging_gpu: None,
        }
    }

    pub fn show_inline(&mut self, ui: &mut Ui, state: &AppState, cmd_tx: &Sender<AppCommand>) {
        if !self.initialized {
            self.cpu_points = fan_curve::normalize(Some(&state.cpu_curve));
            self.gpu_points = fan_curve::normalize(Some(&state.gpu_curve));
            self.initialized = true;
        }

        // Top action bar
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Drag points to customize CPU & GPU fan speeds by temperature.")
                    .size(11.5)
                    .color(TEXT_MUTED),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if vscode_primary_button(ui, "Apply Curves", true, 108.0).clicked() {
                    if state.fan_mode != 0x03 {
                        let _ = cmd_tx.send(AppCommand::SetFanMode(0x03));
                    }
                    let _ = cmd_tx.send(AppCommand::ApplyFanCurves {
                        cpu: self.cpu_points.clone(),
                        gpu: self.gpu_points.clone(),
                    });
                }
                if vscode_button(ui, "Reset Defaults", false, true, 104.0).clicked() {
                    self.cpu_points = fan_curve::default_curve();
                    self.gpu_points = fan_curve::default_curve();
                }
            });
        });

        if let Some((ok, ts)) = state.fan_curve_apply_status
            && ts.elapsed().as_secs_f32() < 3.0
        {
            ui.add_space(4.0);
            let (msg, col) = if ok {
                ("Custom fan curves applied and saved to registry.", STATUS_GREEN)
            } else {
                ("Could not apply fan curves via WMI.", STATUS_RED)
            };
            ui.label(egui::RichText::new(msg).size(11.5).color(col));
        }

        ui.add_space(8.0);

        let gap = 10.0;
        let col_w = (ui.available_width() - gap) * 0.5;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.vertical(|ui| {
                ui.set_width(col_w);
                panel_box(ui, |ui| {
                    draw_curve_graph(
                        ui,
                        "CPU FAN CURVE",
                        CPU_COLOR,
                        state.cpu_temp,
                        &mut self.cpu_points,
                        &mut self.dragging_cpu,
                    );
                });
            });
            ui.vertical(|ui| {
                ui.set_width(col_w);
                panel_box(ui, |ui| {
                    draw_curve_graph(
                        ui,
                        "GPU FAN CURVE",
                        GPU_COLOR,
                        state.gpu_temp,
                        &mut self.gpu_points,
                        &mut self.dragging_gpu,
                    );
                });
            });
        });
    }
}

fn draw_curve_graph(
    ui: &mut Ui,
    title: &str,
    line_color: Color32,
    live_temp: i32,
    points: &mut [CurvePoint],
    dragging: &mut Option<usize>,
) {
    let live_speed = if live_temp > 0 {
        fan_curve::interpolate(points, live_temp)
    } else {
        0
    };

    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).font(bold_font(10.5)).color(line_color));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let txt = if live_temp > 0 {
                format!("{live_temp}°C  ->  {live_speed}%")
            } else {
                "Live: --".into()
            };
            ui.label(egui::RichText::new(txt).size(11.0).color(TEXT_SECONDARY));
        });
    });

    ui.add_space(6.0);
    let desired = Vec2::new(ui.available_width(), 260.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click_and_drag());

    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(4),
        BG_EDITOR,
        Stroke::new(1.0_f32, BORDER_HAIRLINE),
        StrokeKind::Inside,
    );

    let plot = Rect::from_min_max(
        Pos2::new(rect.left() + 34.0, rect.top() + 12.0),
        Pos2::new(rect.right() - 12.0, rect.bottom() - 22.0),
    );

    let to_screen = |temp: i32, speed: i32| -> Pos2 {
        let tx = ((temp - 30) as f32 / 70.0).clamp(0.0, 1.0);
        let ty = (speed as f32 / 100.0).clamp(0.0, 1.0);
        Pos2::new(
            plot.left() + tx * plot.width(),
            plot.bottom() - ty * plot.height(),
        )
    };

    let grid_stroke = Stroke::new(1.0_f32, Color32::from_rgb(24, 24, 30));
    for speed in [0, 25, 50, 75, 100] {
        let y = to_screen(30, speed).y;
        p.line_segment([Pos2::new(plot.left(), y), Pos2::new(plot.right(), y)], grid_stroke);
        p.text(
            Pos2::new(plot.left() - 5.0, y),
            egui::Align2::RIGHT_CENTER,
            format!("{speed}%"),
            egui::FontId::monospace(9.5),
            TEXT_MUTED,
        );
    }
    for temp in [30, 50, 70, 90, 100] {
        let x = to_screen(temp, 0).x;
        p.line_segment([Pos2::new(x, plot.top()), Pos2::new(x, plot.bottom())], grid_stroke);
        p.text(
            Pos2::new(x, plot.bottom() + 4.0),
            egui::Align2::CENTER_TOP,
            format!("{temp}°"),
            egui::FontId::monospace(9.5),
            TEXT_MUTED,
        );
    }

    if resp.drag_started()
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let mut best = None;
        let mut best_dist = 18.0f32;
        for (idx, pt) in points.iter().enumerate() {
            let d = to_screen(pt.temp, pt.speed).distance(pos);
            if d < best_dist {
                best_dist = d;
                best = Some(idx);
            }
        }
        *dragging = best;
    }

    if resp.dragged()
        && let Some(idx) = *dragging
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let new_speed = (((plot.bottom() - pos.y) / plot.height()) * 100.0)
            .round()
            .clamp(10.0, 100.0) as i32;
        points[idx].speed = new_speed;

        if idx > 0 && idx + 1 < points.len() {
            let min_t = points[idx - 1].temp + 2;
            let max_t = points[idx + 1].temp - 2;
            let new_temp = (30.0 + ((pos.x - plot.left()) / plot.width()) * 70.0)
                .round()
                .clamp(min_t as f32, max_t as f32) as i32;
            points[idx].temp = new_temp;
        }
    }

    if resp.drag_stopped() {
        *dragging = None;
    }

    let screen_pts: Vec<Pos2> = points.iter().map(|pt| to_screen(pt.temp, pt.speed)).collect();
    for pair in screen_pts.windows(2) {
        p.line_segment([pair[0], pair[1]], Stroke::new(2.0_f32, line_color));
    }

    if live_temp > 0 {
        let live_pos = to_screen(live_temp.clamp(30, 100), live_speed);
        p.line_segment(
            [Pos2::new(live_pos.x, plot.top()), Pos2::new(live_pos.x, plot.bottom())],
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(line_color.r(), line_color.g(), line_color.b(), 80),
            ),
        );
        p.circle_filled(live_pos, 4.0, Color32::WHITE);
    }

    for (idx, &pos) in screen_pts.iter().enumerate() {
        let active = *dragging == Some(idx);
        p.circle_filled(pos, if active { 6.0 } else { 4.5 }, line_color);
        p.circle_stroke(pos, if active { 6.0 } else { 4.5 }, Stroke::new(1.5_f32, Color32::WHITE));
    }
}
