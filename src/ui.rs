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

// Studio obsidian palette
const BG_CARD: Color32 = Color32::from_rgb(17, 19, 24);
const BG_ELEVATED: Color32 = Color32::from_rgb(26, 29, 37);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(42, 46, 58);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(240, 242, 246);
const TEXT_MUTED: Color32 = Color32::from_rgb(138, 145, 160);
const ACCENT_REC: Color32 = Color32::from_rgb(255, 77, 94);
const ACCENT_REC_HOVER: Color32 = Color32::from_rgb(255, 102, 117);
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
}

impl CleanLoopApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let devices = list_render_devices().unwrap_or_default();
        Self {
            devices,
            selected_idx: 0,
            shared: SharedState::new(),
            worker: None,
            always_on_top: true,
            smooth_l: 0.0,
            smooth_r: 0.0,
        }
    }

    fn refresh_devices(&mut self) {
        if let Ok(list) = list_render_devices() {
            self.devices = list;
            if self.selected_idx >= self.devices.len() {
                self.selected_idx = 0;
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

impl eframe::App for CleanLoopApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let is_recording = self.shared.is_recording.load(Ordering::Relaxed);
        let is_paused = self.shared.is_paused.load(Ordering::Relaxed);

        if is_recording {
            ctx.request_repaint_after(Duration::from_millis(33));
        } else {
            ctx.request_repaint_after(Duration::from_millis(200));
        }

        // Smooth meter ballistics
        let (raw_l, raw_r) = self.shared.peaks();
        self.smooth_l = if raw_l > self.smooth_l {
            raw_l
        } else {
            self.smooth_l * 0.84
        };
        self.smooth_r = if raw_r > self.smooth_r {
            raw_r
        } else {
            self.smooth_r * 0.84
        };

        let frame_style = egui::Frame::NONE
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(egui::Margin::symmetric(14, 10));

        egui::CentralPanel::default()
            .frame(frame_style)
            .show(ctx, |ui| {
                // Top draggable header bar
                let header_resp = ui
                    .horizontal(|ui| {
                        let dot_color = if is_recording && !is_paused {
                            ACCENT_REC
                        } else if is_paused {
                            ACCENT_AMBER
                        } else {
                            TEXT_MUTED
                        };
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter()
                            .circle_filled(rect.center(), 4.0, dot_color);

                        ui.label(
                            egui::RichText::new("CLEANLOOP")
                                .font(FontId::new(10.5, FontFamily::Monospace))
                                .color(TEXT_MUTED)
                                .strong(),
                        );

                        // Pre-FX badge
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
                            .fill(badge_color.gamma_multiply(0.14))
                            .stroke(Stroke::new(1.0, badge_color.gamma_multiply(0.45)))
                            .corner_radius(CornerRadius::same(5))
                            .inner_margin(egui::Margin::symmetric(6, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new(badge_text)
                                        .font(FontId::new(9.0, FontFamily::Monospace))
                                        .color(badge_color)
                                        .strong(),
                                );
                            });

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("×").size(14.0).color(TEXT_MUTED),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Cerrar")
                                .clicked()
                            {
                                if is_recording {
                                    self.shared.stop_requested.store(true, Ordering::SeqCst);
                                    if let Some(h) = self.worker.take() {
                                        let _ = h.join();
                                    }
                                }
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            }

                            let pin_color = if self.always_on_top {
                                ACCENT_CYAN
                            } else {
                                TEXT_MUTED
                            };
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("PIN").size(9.5).color(pin_color),
                                    )
                                    .frame(false),
                                )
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

                ui.add_space(6.0);

                // Timer + Format / Device Selector row
                ui.horizontal(|ui| {
                    let frames = self.shared.frames_captured.load(Ordering::Relaxed);
                    let sr = self.shared.sample_rate.load(Ordering::Relaxed).max(1) as f64;
                    let secs_total = frames as f64 / sr;
                    let mins = (secs_total / 60.0).floor() as u64;
                    let secs = (secs_total % 60.0).floor() as u64;
                    let tenths = ((secs_total.fract()) * 10.0).floor() as u64;

                    ui.label(
                        egui::RichText::new(format!("{mins:02}:{secs:02}.{tenths}"))
                            .font(FontId::new(26.0, FontFamily::Monospace))
                            .color(if is_recording {
                                TEXT_PRIMARY
                            } else {
                                TEXT_MUTED
                            })
                            .strong(),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if is_recording {
                            if let Some(fmt) = self.shared.active_format.lock().unwrap().as_ref() {
                                let khz = fmt.sample_rate as f32 / 1000.0;
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{khz:.1} kHz · {}-bit FLAC",
                                        fmt.flac_bits
                                    ))
                                    .font(FontId::new(10.5, FontFamily::Monospace))
                                    .color(ACCENT_GREEN),
                                );
                            }
                        } else {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("↻").size(12.0).color(TEXT_MUTED),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("Actualizar dispositivos")
                                .clicked()
                            {
                                self.refresh_devices();
                            }

                            let selected_label = self
                                .devices
                                .get(self.selected_idx)
                                .map(|d| d.name.as_str())
                                .unwrap_or("Sin dispositivo");

                            egui::ComboBox::from_id_salt("device_combo")
                                .width(150.0)
                                .selected_text(
                                    egui::RichText::new(selected_label)
                                        .size(11.0)
                                        .color(TEXT_PRIMARY),
                                )
                                .show_ui(ui, |ui| {
                                    for (idx, dev) in self.devices.iter().enumerate() {
                                        let prefix = if dev.is_fxsound { "★ " } else { "" };
                                        let label = format!("{prefix}{}", dev.name);
                                        ui.selectable_value(&mut self.selected_idx, idx, label);
                                    }
                                });
                        }
                    });
                });

                ui.add_space(6.0);

                // Dual-channel stereo peak meter (L / R)
                draw_stereo_meter(ui, self.smooth_l, self.smooth_r);

                ui.add_space(8.0);

                // Controls row
                ui.horizontal(|ui| {
                    let rec_label = if is_recording {
                        "■  Detener"
                    } else {
                        "●  Grabar"
                    };
                    let rec_fill = if is_recording {
                        BG_ELEVATED
                    } else {
                        ACCENT_REC
                    };
                    let rec_stroke = if is_recording {
                        Stroke::new(1.0, ACCENT_REC)
                    } else {
                        Stroke::NONE
                    };
                    let rec_text_color = if is_recording {
                        ACCENT_REC
                    } else {
                        Color32::WHITE
                    };

                    let btn = egui::Button::new(
                        egui::RichText::new(rec_label)
                            .size(12.0)
                            .color(rec_text_color)
                            .strong(),
                    )
                    .fill(rec_fill)
                    .stroke(rec_stroke)
                    .corner_radius(CornerRadius::same(8))
                    .min_size(Vec2::new(104.0, 28.0));

                    if ui.add(btn).on_hover_text("Ctrl/Click para grabar o detener").clicked() {
                        self.toggle_recording();
                    }

                    if is_recording {
                        let pause_text = if is_paused { "▶" } else { "❚❚" };
                        let pause_btn = egui::Button::new(
                            egui::RichText::new(pause_text)
                                .size(11.0)
                                .color(if is_paused { ACCENT_AMBER } else { TEXT_PRIMARY }),
                        )
                        .fill(BG_ELEVATED)
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(32.0, 28.0));

                        if ui.add(pause_btn).on_hover_text("Pausar / Reanudar").clicked() {
                            self.shared.is_paused.store(!is_paused, Ordering::SeqCst);
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let folder_btn = egui::Button::new(
                            egui::RichText::new("📁 Grabaciones")
                                .size(11.0)
                                .color(TEXT_MUTED),
                        )
                        .fill(BG_ELEVATED)
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(96.0, 28.0));

                        if ui
                            .add(folder_btn)
                            .on_hover_text("Abrir Música\\Grabaciones")
                            .clicked()
                        {
                            self.open_recordings_folder();
                        }
                    });
                });

                ui.add_space(4.0);

                // Subtle status footer
                if let Some(err) = self.shared.last_error.lock().unwrap().as_ref() {
                    ui.label(
                        egui::RichText::new(err)
                            .size(10.0)
                            .color(ACCENT_REC),
                    );
                } else if let Some(saved) = self.shared.last_saved_name.lock().unwrap().as_ref() {
                    ui.label(
                        egui::RichText::new(format!("✓ {saved}"))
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

fn draw_stereo_meter(ui: &mut egui::Ui, left: f32, right: f32) {
    let width = ui.available_width();
    let height = 10.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();

    let bar_h = 3.5;
    let gap = 3.0;
    let r_l = Rect::from_min_size(rect.min, Vec2::new(width, bar_h));
    let r_r = Rect::from_min_size(
        Pos2::new(rect.min.x, rect.min.y + bar_h + gap),
        Vec2::new(width, bar_h),
    );

    for (bar_rect, level) in [(r_l, left), (r_r, right)] {
        painter.rect_filled(bar_rect, CornerRadius::same(2), BG_ELEVATED);
        let fill_w = (bar_rect.width() * level.clamp(0.0, 1.0)).max(0.0);
        if fill_w > 0.5 {
            let color = if level > 0.92 {
                ACCENT_REC
            } else if level > 0.70 {
                ACCENT_AMBER
            } else {
                ACCENT_GREEN
            };
            let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
            painter.rect_filled(
                fill_rect,
                CornerRadius::same(2),
                color,
            );
        }
        painter.rect_stroke(
            bar_rect,
            CornerRadius::same(2),
            Stroke::new(0.5, BORDER_SUBTLE),
            StrokeKind::Inside,
        );
    }
}
