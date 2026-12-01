use crate::audio::{
    list_render_devices, recordings_dir, start_recording, AudioDeviceInfo, SharedState,
};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontFamily, FontId, Layout, Pos2, Rect, Sense, Stroke,
    StrokeKind, Vec2, ViewportCommand,
};
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

// Studio obsidian & glassmorphic palette
const BG_CARD: Color32 = Color32::from_rgb(14, 16, 21);
const BG_SURFACE: Color32 = Color32::from_rgb(22, 25, 33);
const BG_SURFACE_HOVER: Color32 = Color32::from_rgb(31, 35, 46);
const BORDER_OUTER: Color32 = Color32::from_rgb(38, 43, 56);
const BORDER_INNER: Color32 = Color32::from_rgb(52, 58, 74);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(242, 244, 248);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(164, 171, 186);
const TEXT_MUTED: Color32 = Color32::from_rgb(108, 115, 130);

const ACCENT_REC: Color32 = Color32::from_rgb(255, 71, 87);
const ACCENT_REC_HOVER: Color32 = Color32::from_rgb(255, 96, 110);
const ACCENT_GREEN: Color32 = Color32::from_rgb(46, 229, 157);
const ACCENT_AMBER: Color32 = Color32::from_rgb(255, 184, 77);
const ACCENT_CYAN: Color32 = Color32::from_rgb(86, 196, 255);

pub struct CleanLoopApp {
    devices: Vec<AudioDeviceInfo>,
    selected_idx: usize,
    shared: Arc<SharedState>,
    worker: Option<JoinHandle<()>>,
    always_on_top: bool,
    smooth_l: f32,
    smooth_r: f32,
    hold_l: f32,
    hold_r: f32,
}

impl CleanLoopApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_visuals(&cc.egui_ctx);
        let devices = match list_render_devices() {
            Ok(list) => list,
            Err(err) => {
                let state = SharedState::new();
                *state.last_error.lock().unwrap() = Some(err);
                return Self {
                    devices: Vec::new(),
                    selected_idx: 0,
                    shared: state,
                    worker: None,
                    always_on_top: true,
                    smooth_l: 0.0,
                    smooth_r: 0.0,
                    hold_l: 0.0,
                    hold_r: 0.0,
                };
            }
        };

        Self {
            devices,
            selected_idx: 0,
            shared: SharedState::new(),
            worker: None,
            always_on_top: true,
            smooth_l: 0.0,
            smooth_r: 0.0,
            hold_l: 0.0,
            hold_r: 0.0,
        }
    }

    fn refresh_devices(&mut self) {
        let current_id = self.devices.get(self.selected_idx).map(|d| d.id.clone());
        match list_render_devices() {
            Ok(list) => {
                self.devices = list;
                self.selected_idx = current_id
                    .and_then(|id| self.devices.iter().position(|d| d.id == id))
                    .unwrap_or(0);
                *self.shared.last_error.lock().unwrap() = None;
            }
            Err(err) => {
                *self.shared.last_error.lock().unwrap() = Some(err);
            }
        }
    }

    fn toggle_recording(&mut self) {
        let recording = self.shared.is_recording.load(Ordering::SeqCst);
        if recording {
            self.shared.stop_requested.store(true, Ordering::SeqCst);
            if let Some(handle) = self.worker.take() {
                let _ = handle.join();
            }
        } else if let Some(dev) = self.devices.get(self.selected_idx) {
            match start_recording(dev.id.clone(), Arc::clone(&self.shared)) {
                Ok(handle) => {
                    self.worker = Some(handle);
                }
                Err(err) => {
                    *self.shared.last_error.lock().unwrap() = Some(err);
                }
            }
        } else {
            *self.shared.last_error.lock().unwrap() =
                Some("No hay dispositivos de salida disponibles".to_string());
        }
    }

    fn open_recordings_folder(&self) {
        let dir = recordings_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = Command::new("explorer").arg(dir).spawn();
    }
}

fn configure_visuals(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_SURFACE;
    visuals.panel_fill = BG_CARD;
    visuals.popup_shadow = egui::epaint::Shadow::NONE;
    visuals.widgets.noninteractive.bg_fill = BG_SURFACE;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_OUTER);
    visuals.widgets.inactive.bg_fill = BG_SURFACE;
    visuals.widgets.inactive.weak_bg_fill = BG_SURFACE;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_OUTER);
    visuals.widgets.hovered.bg_fill = BG_SURFACE_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_SURFACE_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, BORDER_INNER);
    visuals.widgets.active.bg_fill = BG_SURFACE_HOVER;
    visuals.selection.bg_fill = ACCENT_CYAN.gamma_multiply(0.25);
    visuals.selection.stroke = Stroke::new(1.0, ACCENT_CYAN);
    ctx.set_visuals(visuals);
}

impl eframe::App for CleanLoopApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let is_recording = self.shared.is_recording.load(Ordering::Relaxed);
        let is_paused = self.shared.is_paused.load(Ordering::Relaxed);

        if is_recording {
            ctx.request_repaint_after(Duration::from_millis(28));
        } else {
            ctx.request_repaint_after(Duration::from_millis(180));
        }

        // Smooth meter ballistics + peak hold
        let (raw_l, raw_r) = self.shared.peaks();
        self.smooth_l = if raw_l > self.smooth_l {
            raw_l
        } else {
            self.smooth_l * 0.82
        };
        self.smooth_r = if raw_r > self.smooth_r {
            raw_r
        } else {
            self.smooth_r * 0.82
        };
        self.hold_l = if raw_l >= self.hold_l {
            raw_l
        } else {
            (self.hold_l - 0.008).max(0.0)
        };
        self.hold_r = if raw_r >= self.hold_r {
            raw_r
        } else {
            (self.hold_r - 0.008).max(0.0)
        };

        let frame_style = egui::Frame::NONE
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0, BORDER_OUTER))
            .corner_radius(CornerRadius::same(16))
            .inner_margin(egui::Margin::symmetric(16, 12));

        egui::CentralPanel::default()
            .frame(frame_style)
            .show(ctx, |ui| {
                // 1. Top draggable studio bar
                let header_resp = ui
                    .horizontal(|ui| {
                        let dot_color = if is_recording && !is_paused {
                            ACCENT_REC
                        } else if is_paused {
                            ACCENT_AMBER
                        } else {
                            TEXT_MUTED
                        };
                        let (dot_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        if is_recording && !is_paused {
                            ui.painter().circle_filled(
                                dot_rect.center(),
                                5.5,
                                ACCENT_REC.gamma_multiply(0.25),
                            );
                        }
                        ui.painter().circle_filled(dot_rect.center(), 3.5, dot_color);

                        ui.label(
                            egui::RichText::new("CLEANLOOP")
                                .font(FontId::new(10.5, FontFamily::Monospace))
                                .color(TEXT_SECONDARY)
                                .strong(),
                        );

                        let is_fxsound = self
                            .devices
                            .get(self.selected_idx)
                            .map(|d| d.is_fxsound)
                            .unwrap_or(false);
                        let (badge_text, badge_color) = if is_fxsound {
                            ("PRE-FX", ACCENT_GREEN)
                        } else {
                            ("LOOPBACK", ACCENT_CYAN)
                        };
                        egui::Frame::NONE
                            .fill(badge_color.gamma_multiply(0.12))
                            .stroke(Stroke::new(1.0, badge_color.gamma_multiply(0.40)))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(egui::Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(badge_text)
                                        .font(FontId::new(9.0, FontFamily::Monospace))
                                        .color(badge_color)
                                        .strong(),
                                );
                            });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            // Vector Close button
                            let (close_rect, close_resp) =
                                ui.allocate_exact_size(Vec2::splat(18.0), Sense::click());
                            let close_color = if close_resp.hovered() {
                                ACCENT_REC
                            } else {
                                TEXT_MUTED
                            };
                            let c = close_rect.center();
                            let d = 3.8;
                            ui.painter().line_segment(
                                [Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)],
                                Stroke::new(1.5, close_color),
                            );
                            ui.painter().line_segment(
                                [Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)],
                                Stroke::new(1.5, close_color),
                            );
                            if close_resp.on_hover_text("Cerrar").clicked() {
                                if is_recording {
                                    self.shared.stop_requested.store(true, Ordering::SeqCst);
                                    if let Some(h) = self.worker.take() {
                                        let _ = h.join();
                                    }
                                }
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            }

                            ui.add_space(4.0);

                            // Pin Always-On-Top pill
                            let pin_color = if self.always_on_top {
                                ACCENT_CYAN
                            } else {
                                TEXT_MUTED
                            };
                            let pin_btn = egui::Button::new(
                                egui::RichText::new("PIN")
                                    .font(FontId::new(9.0, FontFamily::Monospace))
                                    .color(pin_color)
                                    .strong(),
                            )
                            .fill(if self.always_on_top {
                                ACCENT_CYAN.gamma_multiply(0.12)
                            } else {
                                Color32::TRANSPARENT
                            })
                            .stroke(Stroke::new(
                                1.0,
                                if self.always_on_top {
                                    ACCENT_CYAN.gamma_multiply(0.35)
                                } else {
                                    BORDER_OUTER
                                },
                            ))
                            .corner_radius(CornerRadius::same(5))
                            .min_size(Vec2::new(30.0, 16.0));

                            if ui
                                .add(pin_btn)
                                .on_hover_text("Mantener siempre visible")
                                .clicked()
                            {
                                self.always_on_top = !self.always_on_top;
                                let level = if self.always_on_top {
                                    egui::WindowLevel::AlwaysOnTop
                                } else {
                                    egui::WindowLevel::Normal
                                };
                                ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level));
                            }
                        });
                    })
                    .response;

                if header_resp.interact(Sense::drag()).drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }

                ui.add_space(8.0);

                // 2. Timer & Device / Format readout
                ui.horizontal(|ui| {
                    let frames = self.shared.frames_captured.load(Ordering::Relaxed);
                    let sr = self.shared.sample_rate.load(Ordering::Relaxed).max(1) as f64;
                    let secs_total = frames as f64 / sr;
                    let mins = (secs_total / 60.0).floor() as u64;
                    let secs = (secs_total % 60.0).floor() as u64;
                    let tenths = ((secs_total.fract()) * 10.0).floor() as u64;

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.label(
                            egui::RichText::new(format!("{mins:02}:{secs:02}"))
                                .font(FontId::new(28.0, FontFamily::Monospace))
                                .color(if is_recording {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_SECONDARY
                                })
                                .strong(),
                        );
                        ui.label(
                            egui::RichText::new(format!(".{tenths}"))
                                .font(FontId::new(20.0, FontFamily::Monospace))
                                .color(if is_recording {
                                    ACCENT_REC
                                } else {
                                    TEXT_MUTED
                                })
                                .strong(),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if is_recording {
                            if let Some(fmt) = self.shared.active_format.lock().unwrap().as_ref() {
                                let khz = fmt.sample_rate as f32 / 1000.0;
                                egui::Frame::NONE
                                    .fill(BG_SURFACE)
                                    .stroke(Stroke::new(1.0, BORDER_OUTER))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(egui::Margin::symmetric(8, 4))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{khz:.1} kHz · {}-bit FLAC",
                                                fmt.flac_bits
                                            ))
                                            .font(FontId::new(10.0, FontFamily::Monospace))
                                            .color(ACCENT_GREEN),
                                        );
                                    });
                            }
                        } else {
                            // Vector Refresh button
                            let (ref_rect, ref_resp) =
                                ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                            let ref_bg = if ref_resp.hovered() {
                                BG_SURFACE_HOVER
                            } else {
                                BG_SURFACE
                            };
                            ui.painter().rect_filled(
                                ref_rect,
                                CornerRadius::same(6),
                                ref_bg,
                            );
                            ui.painter().rect_stroke(
                                ref_rect,
                                CornerRadius::same(6),
                                Stroke::new(1.0, BORDER_OUTER),
                                StrokeKind::Inside,
                            );
                            draw_refresh_icon(
                                ui.painter(),
                                ref_rect.center(),
                                if ref_resp.hovered() {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_SECONDARY
                                },
                            );
                            if ref_resp.on_hover_text("Actualizar dispositivos").clicked() {
                                self.refresh_devices();
                            }

                            let selected_label = self
                                .devices
                                .get(self.selected_idx)
                                .map(|d| d.name.as_str())
                                .unwrap_or("Sin dispositivo");

                            egui::ComboBox::from_id_salt("device_combo")
                                .width(142.0)
                                .selected_text(
                                    egui::RichText::new(selected_label)
                                        .size(11.0)
                                        .color(TEXT_PRIMARY),
                                )
                                .show_ui(ui, |ui| {
                                    for (idx, dev) in self.devices.iter().enumerate() {
                                        let tag = if dev.is_fxsound {
                                            "[Pre-FX] "
                                        } else if dev.is_default {
                                            "[Default] "
                                        } else {
                                            ""
                                        };
                                        let label = format!("{tag}{}", dev.name);
                                        ui.selectable_value(&mut self.selected_idx, idx, label);
                                    }
                                });
                        }
                    });
                });

                ui.add_space(8.0);

                // 3. Segmented Studio LED Stereo Meter (L / R)
                draw_segmented_stereo_meter(
                    ui,
                    self.smooth_l,
                    self.smooth_r,
                    self.hold_l,
                    self.hold_r,
                );

                ui.add_space(10.0);

                // 4. Bottom Action Bar
                ui.horizontal(|ui| {
                    let rec_resp = draw_record_button(ui, is_recording);
                    if rec_resp.clicked() {
                        self.toggle_recording();
                    }

                    if is_recording {
                        let pause_resp = draw_pause_button(ui, is_paused);
                        if pause_resp
                            .on_hover_text(if is_paused { "Reanudar" } else { "Pausar" })
                            .clicked()
                        {
                            self.shared.is_paused.store(!is_paused, Ordering::SeqCst);
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let folder_resp = draw_folder_button(ui);
                        if folder_resp
                            .on_hover_text("Abrir Música\\Grabaciones")
                            .clicked()
                        {
                            self.open_recordings_folder();
                        }
                    });
                });

                ui.add_space(6.0);

                // 5. Status Footer
                if let Some(err) = self.shared.last_error.lock().unwrap().as_ref() {
                    ui.label(egui::RichText::new(err).size(10.0).color(ACCENT_REC));
                } else if let Some(saved) = self.shared.last_saved_name.lock().unwrap().as_ref() {
                    ui.label(
                        egui::RichText::new(format!("Guardado: {saved}"))
                            .font(FontId::new(10.0, FontFamily::Monospace))
                            .color(ACCENT_GREEN),
                    );
                } else {
                    ui.label(
                        egui::RichText::new("Música\\Grabaciones · FLAC sin pérdida")
                            .size(10.0)
                            .color(TEXT_MUTED),
                    );
                }
            });
    }
}

fn draw_record_button(ui: &mut egui::Ui, is_recording: bool) -> egui::Response {
    let size = Vec2::new(108.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();

    let (fill, stroke) = if is_recording {
        (
            if hovered {
                BG_SURFACE_HOVER
            } else {
                BG_SURFACE
            },
            Stroke::new(1.0, ACCENT_REC),
        )
    } else {
        (
            if hovered {
                ACCENT_REC_HOVER
            } else {
                ACCENT_REC
            },
            Stroke::NONE,
        )
    };

    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    if stroke != Stroke::NONE {
        ui.painter()
            .rect_stroke(rect, CornerRadius::same(8), stroke, StrokeKind::Inside);
    }

    // Vector icon (circle for Record, rounded square for Stop)
    let icon_center = Pos2::new(rect.min.x + 20.0, rect.center().y);
    if is_recording {
        let sq = Rect::from_center_size(icon_center, Vec2::splat(9.0));
        ui.painter()
            .rect_filled(sq, CornerRadius::same(2), ACCENT_REC);
    } else {
        ui.painter().circle_filled(icon_center, 4.5, Color32::WHITE);
    }

    let text = if is_recording { "Detener" } else { "Grabar" };
    let text_color = if is_recording {
        ACCENT_REC
    } else {
        Color32::WHITE
    };
    ui.painter().text(
        Pos2::new(rect.min.x + 34.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        FontId::proportional(12.5),
        text_color,
    );

    resp
}

fn draw_pause_button(ui: &mut egui::Ui, is_paused: bool) -> egui::Response {
    let size = Vec2::new(32.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if resp.hovered() {
        BG_SURFACE_HOVER
    } else {
        BG_SURFACE
    };
    let border = if is_paused {
        ACCENT_AMBER.gamma_multiply(0.6)
    } else {
        BORDER_OUTER
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    let c = rect.center();
    let icon_color = if is_paused { ACCENT_AMBER } else { TEXT_PRIMARY };
    if is_paused {
        // Play triangle
        let pts = vec![
            Pos2::new(c.x - 3.0, c.y - 5.0),
            Pos2::new(c.x + 5.0, c.y),
            Pos2::new(c.x - 3.0, c.y + 5.0),
        ];
        ui.painter()
            .add(egui::Shape::convex_polygon(pts, icon_color, Stroke::NONE));
    } else {
        // Pause bars
        let b1 = Rect::from_center_size(Pos2::new(c.x - 3.0, c.y), Vec2::new(2.5, 9.0));
        let b2 = Rect::from_center_size(Pos2::new(c.x + 3.0, c.y), Vec2::new(2.5, 9.0));
        ui.painter()
            .rect_filled(b1, CornerRadius::same(1), icon_color);
        ui.painter()
            .rect_filled(b2, CornerRadius::same(1), icon_color);
    }

    resp
}

fn draw_folder_button(ui: &mut egui::Ui) -> egui::Response {
    let size = Vec2::new(112.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let fill = if resp.hovered() {
        BG_SURFACE_HOVER
    } else {
        BG_SURFACE
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(8),
        Stroke::new(
            1.0,
            if resp.hovered() {
                BORDER_INNER
            } else {
                BORDER_OUTER
            },
        ),
        StrokeKind::Inside,
    );

    let icon_color = if resp.hovered() {
        TEXT_PRIMARY
    } else {
        TEXT_SECONDARY
    };
    // Crisp vector folder icon
    let fx = rect.min.x + 12.0;
    let fy = rect.center().y - 4.5;
    let tab = Rect::from_min_size(Pos2::new(fx, fy), Vec2::new(5.5, 2.5));
    let body = Rect::from_min_size(Pos2::new(fx, fy + 2.0), Vec2::new(12.0, 7.5));
    ui.painter()
        .rect_filled(tab, CornerRadius::same(1), icon_color);
    ui.painter()
        .rect_filled(body, CornerRadius::same(2), icon_color);

    ui.painter().text(
        Pos2::new(rect.min.x + 30.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        "Grabaciones",
        FontId::proportional(11.5),
        icon_color,
    );

    resp
}

fn draw_refresh_icon(painter: &egui::Painter, c: Pos2, color: Color32) {
    let r = 5.0;
    let mut pts = Vec::with_capacity(14);
    for i in 0..14 {
        let a = -0.3 + (i as f32 / 13.0) * 4.8;
        pts.push(Pos2::new(c.x + r * a.cos(), c.y + r * a.sin()));
    }
    painter.add(egui::Shape::line(pts, Stroke::new(1.5, color)));
    // Arrowhead
    painter.line_segment(
        [Pos2::new(c.x + 4.5, c.y - 1.5), Pos2::new(c.x + 6.5, c.y - 4.0)],
        Stroke::new(1.4, color),
    );
    painter.line_segment(
        [Pos2::new(c.x + 4.5, c.y - 1.5), Pos2::new(c.x + 1.8, c.y - 2.2)],
        Stroke::new(1.4, color),
    );
}

fn draw_segmented_stereo_meter(
    ui: &mut egui::Ui,
    left: f32,
    right: f32,
    hold_l: f32,
    hold_r: f32,
) {
    let total_w = ui.available_width();
    let total_h = 16.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(total_w, total_h), Sense::hover());
    let painter = ui.painter();

    let label_w = 12.0;
    let bar_x = rect.min.x + label_w;
    let bar_w = (total_w - label_w).max(40.0);
    let segments = 28usize;
    let seg_gap = 2.0;
    let seg_w = ((bar_w - seg_gap * (segments as f32 - 1.0)) / segments as f32).max(2.0);
    let row_h = 5.0;
    let row_gap = 4.0;

    for (row_idx, (ch_label, level, hold)) in
        [("L", left, hold_l), ("R", right, hold_r)].into_iter().enumerate()
    {
        let y = rect.min.y + row_idx as f32 * (row_h + row_gap);
        painter.text(
            Pos2::new(rect.min.x + 2.0, y + row_h * 0.5),
            egui::Align2::LEFT_CENTER,
            ch_label,
            FontId::new(8.5, FontFamily::Monospace),
            TEXT_MUTED,
        );

        let active_segs = ((level.clamp(0.0, 1.0)) * segments as f32).round() as usize;
        let hold_seg = if hold > 0.02 {
            Some(
                ((hold.clamp(0.0, 1.0)) * (segments as f32 - 1.0))
                    .round()
                    .clamp(0.0, (segments - 1) as f32) as usize,
            )
        } else {
            None
        };

        for s in 0..segments {
            let x = bar_x + s as f32 * (seg_w + seg_gap);
            let seg_rect = Rect::from_min_size(Pos2::new(x, y), Vec2::new(seg_w, row_h));
            let frac = s as f32 / segments as f32;
            let lit_color = if frac > 0.85 {
                ACCENT_REC
            } else if frac > 0.65 {
                ACCENT_AMBER
            } else {
                ACCENT_GREEN
            };

            let color = if s < active_segs {
                lit_color
            } else if hold_seg == Some(s) {
                lit_color.gamma_multiply(0.85)
            } else {
                BG_SURFACE
            };

            painter.rect_filled(seg_rect, CornerRadius::same(1), color);
        }
    }
}
