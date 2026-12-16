use chrono::{DateTime, Utc};
use eframe::egui;
use hh_core::{
    assess_cpu, assess_disk, assess_gpu, assess_gpu_memory, assess_memory, CpuSnapshot,
    DiskSnapshot, GpuSnapshot, HealthAssessment, HealthStatus, MemorySnapshot, SystemInfoSnapshot,
    SystemSnapshot,
};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

const BG: egui::Color32 = egui::Color32::from_rgb(16, 21, 29);
const SIDEBAR: egui::Color32 = egui::Color32::from_rgb(20, 27, 36);
const CARD: egui::Color32 = egui::Color32::from_rgb(26, 35, 46);
const CARD_HOVER: egui::Color32 = egui::Color32::from_rgb(34, 45, 58);
const BORDER: egui::Color32 = egui::Color32::from_rgb(52, 66, 82);
const TEXT: egui::Color32 = egui::Color32::from_rgb(230, 237, 243);
const MUTED: egui::Color32 = egui::Color32::from_rgb(157, 171, 186);
const GREEN: egui::Color32 = egui::Color32::from_rgb(117, 214, 176);
const BLUE: egui::Color32 = egui::Color32::from_rgb(125, 184, 226);
const AMBER: egui::Color32 = egui::Color32::from_rgb(233, 182, 107);
const RED: egui::Color32 = egui::Color32::from_rgb(235, 112, 121);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    English,
    Russian,
}

impl Language {
    fn text(self, english: &'static str, russian: &'static str) -> &'static str {
        match self {
            Self::English => english,
            Self::Russian => russian,
        }
    }

    fn toggle(self) -> Self {
        match self {
            Self::English => Self::Russian,
            Self::Russian => Self::English,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DashboardTab {
    Cpu,
    Gpu,
    Memory,
    System,
}

#[derive(Clone, Copy, Default)]
struct HistorySample {
    cpu: f32,
    memory: f32,
    gpu: Option<f32>,
}

pub struct Dashboard {
    snapshot: SystemSnapshot,
    language: Language,
    active_tab: DashboardTab,
    history: VecDeque<HistorySample>,
    last_history_at: Option<DateTime<Utc>>,
    refresh_requested: bool,
    clear_standby_requested: bool,
    show_clear_confirmation: bool,
    cleanup_result: Option<Result<(), String>>,
    support_summary_copied_at: Option<Instant>,
}

impl Dashboard {
    pub fn new(snapshot: SystemSnapshot) -> Self {
        let mut dashboard = Self {
            snapshot,
            language: Language::Russian,
            active_tab: DashboardTab::Cpu,
            history: VecDeque::with_capacity(60),
            last_history_at: None,
            refresh_requested: false,
            clear_standby_requested: false,
            show_clear_confirmation: false,
            cleanup_result: None,
            support_summary_copied_at: None,
        };
        dashboard.record_history();
        dashboard
    }

    pub fn update_snapshot(&mut self, snapshot: SystemSnapshot) {
        self.snapshot = snapshot;
        self.record_history();
    }

    pub fn take_refresh_request(&mut self) -> bool {
        std::mem::take(&mut self.refresh_requested)
    }

    pub fn take_clear_standby_request(&mut self) -> bool {
        std::mem::take(&mut self.clear_standby_requested)
    }

    pub fn set_cleanup_result(&mut self, result: Result<(), String>) {
        self.cleanup_result = Some(result);
    }

    fn diagnostic_summary(&self) -> String {
        let snapshot = &self.snapshot;
        let memory = &snapshot.memory;
        let disks = snapshot
            .disks
            .iter()
            .filter(|disk| disk.total_bytes > 0)
            .map(|disk| {
                let available = disk.available_bytes.min(disk.total_bytes);
                format!(
                    "- {} free of {}",
                    format_bytes(available, Language::English),
                    format_bytes(disk.total_bytes, Language::English),
                )
            })
            .collect::<Vec<_>>();
        let gpus = snapshot
            .gpus
            .iter()
            .map(|gpu| {
                let usage = gpu
                    .utilization_percent
                    .map(|usage| format!("{usage}% load"))
                    .unwrap_or_else(|| "telemetry unavailable".to_owned());
                format!("- {}: {usage}", gpu.name)
            })
            .collect::<Vec<_>>();

        format!(
            "Hardware Health support summary\nGenerated: {} UTC\n\nSystem\n- OS: {}\n- Architecture: {}\n\nCPU\n- {}\n- {:.0}% load, {} MHz, {} logical cores\n\nMemory\n- {} available of {}\n\nGraphics\n{}\n\nStorage\n{}\n\nReview this summary before sharing. It excludes the computer name and storage paths.",
            snapshot.captured_at.format("%Y-%m-%d %H:%M:%S"),
            snapshot.system.os_version.as_deref().or(snapshot.system.os_name.as_deref()).unwrap_or("Unavailable"),
            snapshot.system.cpu_architecture.as_deref().unwrap_or("Unavailable"),
            snapshot.cpu.name,
            snapshot.cpu.usage_percent,
            snapshot.cpu.frequency_mhz,
            snapshot.cpu.logical_cores,
            format_bytes(memory.available_bytes.min(memory.total_bytes), Language::English),
            format_bytes(memory.total_bytes, Language::English),
            if gpus.is_empty() { "- No GPU telemetry reported".to_owned() } else { gpus.join("\n") },
            if disks.is_empty() { "- No storage capacity reported".to_owned() } else { disks.join("\n") },
        )
    }

    fn record_history(&mut self) {
        let captured_at = self.snapshot.captured_at;
        if self
            .last_history_at
            .map(|last| captured_at.signed_duration_since(last).num_seconds() < 2)
            .unwrap_or(false)
        {
            return;
        }

        let snapshot = &self.snapshot;
        let gpu_samples = snapshot
            .gpus
            .iter()
            .filter_map(|gpu| gpu.utilization_percent)
            .map(|usage| usage as f32)
            .collect::<Vec<_>>();
        let gpu = if gpu_samples.is_empty() {
            None
        } else {
            Some(gpu_samples.iter().sum::<f32>() / gpu_samples.len() as f32)
        };
        let sample = HistorySample {
            cpu: snapshot.cpu.usage_percent.clamp(0.0, 100.0),
            memory: if snapshot.memory.total_bytes == 0 {
                0.0
            } else {
                (snapshot.memory.used_bytes as f64 / snapshot.memory.total_bytes as f64)
                    .clamp(0.0, 1.0) as f32
                    * 100.0
            },
            gpu,
        };

        if self.history.len() == 60 {
            self.history.pop_front();
        }
        self.history.push_back(sample);
        self.last_history_at = Some(captured_at);
    }
}

impl eframe::App for Dashboard {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = BG;
        visuals.window_fill = CARD;
        visuals.extreme_bg_color = BG;
        visuals.faint_bg_color = CARD;
        visuals.override_text_color = Some(TEXT);
        visuals.widgets.noninteractive.bg_fill = CARD;
        visuals.widgets.noninteractive.fg_stroke.color = TEXT;
        visuals.widgets.inactive.bg_fill = CARD;
        visuals.widgets.inactive.fg_stroke.color = MUTED;
        visuals.widgets.hovered.bg_fill = CARD_HOVER;
        visuals.widgets.active.bg_fill = egui::Color32::from_rgb(35, 51, 72);
        visuals.selection.bg_fill = GREEN;
        visuals.selection.stroke.color = BG;
        ctx.set_visuals(visuals);

        let language = self.language;
        egui::SidePanel::left("hardware_health_navigation")
            .exact_width(204.0)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(SIDEBAR)
                    .inner_margin(egui::Margin::same(16.0)),
            )
            .show(ctx, |ui| {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    egui::Frame::none()
                        .fill(GREEN)
                        .rounding(egui::Rounding::same(10.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 9.0))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("H").size(20.0).strong().color(BG));
                        });
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("HARDWARE")
                                .size(13.0)
                                .strong()
                                .color(TEXT),
                        );
                        ui.label(
                            egui::RichText::new("HEALTH")
                                .size(10.0)
                                .strong()
                                .color(GREEN),
                        );
                    });
                });

                ui.add_space(30.0);
                ui.label(
                    egui::RichText::new(language.text("Monitoring", "Мониторинг"))
                        .size(9.0)
                        .strong()
                        .color(MUTED)
                        .extra_letter_spacing(1.5),
                );
                ui.add_space(10.0);

                if navigation_item(
                    ui,
                    language.text("Processor", "Процессор"),
                    language.text("CPU load and health", "Нагрузка и состояние"),
                    self.active_tab == DashboardTab::Cpu,
                    GREEN,
                ) {
                    self.active_tab = DashboardTab::Cpu;
                }
                ui.add_space(5.0);
                if navigation_item(
                    ui,
                    language.text("Graphics", "Графика"),
                    language.text("GPU telemetry", "Датчики видеокарты"),
                    self.active_tab == DashboardTab::Gpu,
                    BLUE,
                ) {
                    self.active_tab = DashboardTab::Gpu;
                }
                ui.add_space(5.0);
                if navigation_item(
                    ui,
                    language.text("Memory", "Память"),
                    language.text("RAM usage and tools", "Использование и инструменты"),
                    self.active_tab == DashboardTab::Memory,
                    egui::Color32::from_rgb(181, 145, 255),
                ) {
                    self.active_tab = DashboardTab::Memory;
                }
                ui.add_space(5.0);
                if navigation_item(
                    ui,
                    language.text("System", "Система"),
                    language.text("OS and storage", "ОС и накопители"),
                    self.active_tab == DashboardTab::System,
                    AMBER,
                ) {
                    self.active_tab = DashboardTab::System;
                }

                ui.add_space(24.0);
                card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("●").size(10.0).color(GREEN));
                        ui.label(
                            egui::RichText::new(
                                language.text("Monitoring active", "Мониторинг активен"),
                            )
                            .size(11.0)
                            .strong()
                            .color(TEXT),
                        );
                    });
                    ui.add_space(5.0);
                    ui.label(
                        egui::RichText::new(language.text(
                            "Sensors update every 2 seconds",
                            "Обновление датчиков каждые 2 сек.",
                        ))
                        .size(9.0)
                        .color(MUTED),
                    );
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(egui::Margin {
                left: 26.0,
                right: 26.0,
                top: 22.0,
                bottom: 20.0,
            }))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let (title, subtitle) = match self.active_tab {
                            DashboardTab::Cpu => (
                                language.text("Processor", "Процессор"),
                                language.text(
                                    "Live processor telemetry and thermal status",
                                    "Текущая нагрузка и температурное состояние процессора",
                                ),
                            ),
                            DashboardTab::Gpu => (
                                language.text("Graphics", "Графика"),
                                language.text(
                                    "Graphics adapter performance and sensor readings",
                                    "Производительность видеокарты и показания датчиков",
                                ),
                            ),
                            DashboardTab::Memory => (
                                language.text("Memory", "Память"),
                                language.text(
                                    "System memory usage, trends and cache tools",
                                    "Использование ОЗУ, история нагрузки и инструменты кэша",
                                ),
                            ),
                            DashboardTab::System => (
                                language.text("System", "Система"),
                                language.text(
                                    "Operating system, device and storage details",
                                    "Сведения об ОС, компьютере и накопителях",
                                ),
                            ),
                        };

                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(
                                    egui::RichText::new(language.text(
                                        "Hardware overview",
                                        "Состояние компонентов",
                                    ))
                                    .size(9.0)
                                    .strong()
                                    .color(GREEN)
                                    .extra_letter_spacing(1.4),
                                );
                                ui.add_space(4.0);
                                ui.heading(
                                    egui::RichText::new(title)
                                        .size(30.0)
                                        .strong()
                                        .color(TEXT),
                                );
                                ui.label(
                                    egui::RichText::new(subtitle)
                                        .size(12.0)
                                        .color(MUTED),
                                );
                            });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .button(language.text("Copy support summary", "Скопировать сводку"))
                                        .on_hover_text(language.text(
                                            "Copies a privacy-conscious support summary. Review it before sharing.",
                                            "Копирует сводку для поддержки без имени компьютера и путей. Проверьте её перед отправкой.",
                                        ))
                                        .clicked()
                                    {
                                        ctx.copy_text(self.diagnostic_summary());
                                        self.support_summary_copied_at = Some(Instant::now());
                                    }
                                    if ui
                                        .button(language.text("RU", "EN"))
                                        .on_hover_text(language.text(
                                            "Switch language",
                                            "Сменить язык",
                                        ))
                                        .clicked()
                                    {
                                        self.language = self.language.toggle();
                                    }
                                    if ui
                                        .button(language.text("Refresh", "Обновить"))
                                        .clicked()
                                    {
                                        self.refresh_requested = true;
                                    }
                                },
                            );
                        });

                        ui.add_space(18.0);
                        status_strip(
                            ui,
                            language,
                            self.snapshot.captured_at.format("%H:%M:%S").to_string(),
                            self.support_summary_copied_at
                                .is_some_and(|copied_at| copied_at.elapsed() < Duration::from_secs(4)),
                        );
                        ui.add_space(18.0);

                        match self.active_tab {
                            DashboardTab::Cpu => {
                                cpu_card(ui, &self.snapshot.cpu, language);
                                ui.add_space(14.0);
                                cpu_cores_card(ui, &self.snapshot.cpu.cores, language);
                                ui.add_space(14.0);
                                telemetry_chart(
                                    ui,
                                    language.text("CPU LOAD HISTORY", "ИСТОРИЯ НАГРУЗКИ CPU"),
                                    language.text(
                                        "Usage over the last two minutes",
                                        "Загрузка за последние две минуты",
                                    ),
                                    &self
                                        .history
                                        .iter()
                                        .map(|sample| Some(sample.cpu))
                                        .collect::<Vec<_>>(),
                                    GREEN,
                                    language,
                                );
                            }
                            DashboardTab::Gpu => {
                                gpu_section(ui, &self.snapshot.gpus, language);
                                ui.add_space(14.0);
                                telemetry_chart(
                                    ui,
                                    language.text("GPU LOAD HISTORY", "ИСТОРИЯ НАГРУЗКИ GPU"),
                                    language.text(
                                        "Average utilization across detected adapters",
                                        "Средняя загрузка обнаруженных адаптеров",
                                    ),
                                    &self
                                        .history
                                        .iter()
                                        .map(|sample| sample.gpu)
                                        .collect::<Vec<_>>(),
                                    BLUE,
                                    language,
                                );
                            }
                            DashboardTab::Memory => {
                                memory_card(ui, &self.snapshot.memory, language);
                                ui.add_space(14.0);
                                telemetry_chart(
                                    ui,
                                    language.text(
                                        "MEMORY USAGE HISTORY",
                                        "ИСТОРИЯ ИСПОЛЬЗОВАНИЯ ОЗУ",
                                    ),
                                    language.text(
                                        "System memory usage over the last two minutes",
                                        "Использование оперативной памяти за последние две минуты",
                                    ),
                                    &self
                                        .history
                                        .iter()
                                        .map(|sample| Some(sample.memory))
                                        .collect::<Vec<_>>(),
                                    egui::Color32::from_rgb(181, 145, 255),
                                    language,
                                );
                                ui.add_space(14.0);
                                memory_tools(
                                    ui,
                                    language,
                                    &mut self.show_clear_confirmation,
                                    &self.cleanup_result,
                                );
                            }
                            DashboardTab::System => {
                                system_card(ui, &self.snapshot.system, language);
                                ui.add_space(14.0);
                                storage_section(ui, &self.snapshot.disks, language);
                            }
                        }

                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(language.text(
                                "Thermal status reflects current sensor readings; it does not measure hardware wear.",
                                "Температурный статус основан на текущих показаниях датчиков и не измеряет физический износ.",
                            ))
                            .size(10.0)
                            .color(MUTED),
                        );
                    });
            });

        if self.show_clear_confirmation
            && show_clear_confirmation(ctx, self.language, &mut self.show_clear_confirmation)
        {
            self.clear_standby_requested = true;
            self.cleanup_result = None;
        }

        ctx.request_repaint_after(std::time::Duration::from_secs(1));
    }
}

fn navigation_item(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    selected: bool,
    accent: egui::Color32,
) -> bool {
    let size = egui::vec2(ui.available_width(), 60.0);
    let response = ui.allocate_response(size, egui::Sense::click());
    let rect = response.rect;
    let fill = if selected {
        CARD_HOVER
    } else if response.hovered() {
        egui::Color32::from_rgb(20, 29, 45)
    } else {
        SIDEBAR
    };

    ui.painter()
        .rect_filled(rect, egui::Rounding::same(9.0), fill);
    if selected {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.left_top(), egui::vec2(3.0, rect.height())),
            egui::Rounding::same(2.0),
            accent,
        );
    }

    ui.painter().circle_filled(
        rect.left_top() + egui::vec2(17.0, 20.0),
        if selected { 4.0 } else { 2.5 },
        if selected { accent } else { BORDER },
    );
    ui.painter().text(
        rect.left_top() + egui::vec2(32.0, 19.0),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(12.0),
        if selected { TEXT } else { MUTED },
    );
    ui.painter().text(
        rect.left_top() + egui::vec2(32.0, 40.0),
        egui::Align2::LEFT_CENTER,
        subtitle,
        egui::FontId::proportional(9.0),
        MUTED,
    );
    response.clicked()
}

fn status_strip(
    ui: &mut egui::Ui,
    language: Language,
    updated_at: String,
    support_summary_copied: bool,
) {
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("●").size(11.0).color(GREEN));
            ui.label(
                egui::RichText::new(language.text("Monitoring", "Мониторинг"))
                    .size(10.0)
                    .strong()
                    .color(GREEN),
            );
            ui.separator();
            ui.label(
                egui::RichText::new(
                    language.text("Sensor readings are updating", "Датчики обновляют показания"),
                )
                .size(10.0)
                .color(TEXT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if support_summary_copied {
                    ui.label(
                        egui::RichText::new(language.text("Support summary copied", "Сводка скопирована"))
                            .size(9.0)
                            .color(GREEN),
                    );
                    ui.add_space(16.0);
                }
                ui.label(
                    egui::RichText::new(format!(
                        "{} {updated_at} UTC",
                        language.text("Updated", "Обновлено")
                    ))
                    .size(9.0)
                    .color(MUTED),
                );
            });
        });
    });
}

fn telemetry_chart(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    samples: &[Option<f32>],
    accent: egui::Color32,
    language: Language,
) {
    card(ui, |ui| {
        section_header(ui, title, language.text("2 MIN", "2 МИН"), accent);
        ui.add_space(4.0);
        ui.label(egui::RichText::new(subtitle).size(10.0).color(MUTED));
        ui.add_space(12.0);

        let values = samples
            .iter()
            .filter_map(|sample| *sample)
            .collect::<Vec<_>>();
        let current = samples.last().copied().flatten();
        let average = if values.is_empty() {
            None
        } else {
            Some(values.iter().sum::<f32>() / values.len() as f32)
        };
        let peak = values.iter().copied().reduce(f32::max);

        ui.horizontal(|ui| {
            chart_stat(ui, language.text("CURRENT", "СЕЙЧАС"), current, accent);
            ui.add_space(24.0);
            chart_stat(ui, language.text("AVERAGE", "СРЕДНЕЕ"), average, TEXT);
            ui.add_space(24.0);
            chart_stat(ui, language.text("PEAK", "ПИК"), peak, MUTED);
        });
        ui.add_space(12.0);

        let (rect, response) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 142.0),
            egui::Sense::hover(),
        );
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, egui::Rounding::same(8.0), BG);

        let plot = egui::Rect::from_min_max(
            rect.left_top() + egui::vec2(38.0, 8.0),
            rect.right_bottom() - egui::vec2(8.0, 22.0),
        );
        for percent in [0.0_f32, 25.0, 50.0, 75.0, 100.0] {
            let y = egui::lerp(plot.bottom()..=plot.top(), percent / 100.0);
            painter.line_segment(
                [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
                egui::Stroke::new(
                    1.0_f32,
                    egui::Color32::from_rgba_unmultiplied(130, 150, 175, 35),
                ),
            );
        }

        for (index, percent) in [100, 50, 0].into_iter().enumerate() {
            let y = plot.top() + index as f32 * plot.height() / 2.0;
            painter.text(
                egui::pos2(rect.left() + 6.0, y),
                egui::Align2::LEFT_CENTER,
                format!("{percent}%"),
                egui::FontId::proportional(9.0),
                MUTED,
            );
        }

        let mut segment = Vec::new();
        for (index, sample) in samples.iter().enumerate() {
            if let Some(value) = sample {
                let x = if samples.len() <= 1 {
                    plot.right()
                } else {
                    egui::lerp(
                        plot.left()..=plot.right(),
                        index as f32 / (samples.len() - 1) as f32,
                    )
                };
                let y = egui::lerp(plot.bottom()..=plot.top(), value.clamp(0.0, 100.0) / 100.0);
                segment.push(egui::pos2(x, y));
            } else if segment.len() > 1 {
                painter.add(egui::Shape::line(
                    std::mem::take(&mut segment),
                    egui::Stroke::new(2.0_f32, accent),
                ));
            } else {
                segment.clear();
            }
        }
        if values.is_empty() {
            painter.text(
                plot.center(),
                egui::Align2::CENTER_CENTER,
                language.text("Waiting for telemetry", "Ожидание телеметрии"),
                egui::FontId::proportional(11.0),
                MUTED,
            );
        } else if segment.len() > 1 {
            painter.add(egui::Shape::line(
                segment,
                egui::Stroke::new(2.0_f32, accent),
            ));
        } else if let Some(point) = segment.first() {
            painter.circle_filled(*point, 3.0, accent);
        }

        painter.text(
            egui::pos2(plot.left(), rect.bottom() - 7.0),
            egui::Align2::LEFT_CENTER,
            language.text("2 min ago", "2 мин. назад"),
            egui::FontId::proportional(9.0),
            MUTED,
        );
        painter.text(
            egui::pos2(plot.right(), rect.bottom() - 7.0),
            egui::Align2::RIGHT_CENTER,
            language.text("now", "сейчас"),
            egui::FontId::proportional(9.0),
            MUTED,
        );

        response.on_hover_text(language.text(
            "Samples are collected every two seconds.",
            "Показания записываются каждые две секунды.",
        ));
    });
}

fn chart_stat(ui: &mut egui::Ui, label: &str, value: Option<f32>, color: egui::Color32) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(label).size(8.0).strong().color(MUTED));
        ui.add_space(3.0);
        ui.label(
            egui::RichText::new(
                value
                    .map(|value| format!("{value:.0}%"))
                    .unwrap_or_else(|| "--".into()),
            )
            .size(15.0)
            .strong()
            .color(color),
        );
    });
}

fn cpu_card(ui: &mut egui::Ui, cpu: &CpuSnapshot, language: Language) {
    card(ui, |ui| {
        section_header(ui, language.text("PROCESSOR", "ПРОЦЕССОР"), "CPU", GREEN);
        ui.add_space(12.0);

        let name = if cpu.name == "Unknown CPU" {
            language.text("Unknown CPU", "Неизвестный процессор")
        } else {
            &cpu.name
        };
        ui.label(egui::RichText::new(name).size(15.0).strong().color(TEXT));
        ui.add_space(14.0);

        let usage = cpu.usage_percent.clamp(0.0, 100.0);
        ui.columns(2, |columns| {
            let main = &mut columns[0];
            main.label(
                egui::RichText::new(format!("{usage:.0}%"))
                    .size(52.0)
                    .strong()
                    .color(GREEN),
            );
            main.label(
                egui::RichText::new(language.text("Processor load", "Загрузка процессора"))
                    .size(11.0)
                    .color(MUTED),
            );
            main.add_space(10.0);
            main.add(
                egui::ProgressBar::new(usage / 100.0)
                    .desired_height(8.0)
                    .fill(GREEN)
                    .show_percentage(),
            );

            let details = &mut columns[1];
            health_badge(details, &assess_cpu(cpu), language);
            details.add_space(18.0);
            metric(
                details,
                language.text("TEMPERATURE", "ТЕМПЕРАТУРА"),
                &cpu.temperature_c
                    .map(|value| format!("{value:.0} °C"))
                    .unwrap_or_else(|| language.text("Unavailable", "Недоступна").to_owned()),
            );
            details.add_space(14.0);
            details.horizontal(|ui| {
                metric(
                    ui,
                    language.text("FREQUENCY", "ЧАСТОТА"),
                    &format!("{} MHz", cpu.frequency_mhz),
                );
                ui.add_space(28.0);
                metric(
                    ui,
                    language.text("CORES", "ЯДРА"),
                    &cpu.logical_cores.to_string(),
                );
            });
        });
    });
}

fn cpu_cores_card(ui: &mut egui::Ui, cores: &[hh_core::CpuCoreSnapshot], language: Language) {
    card(ui, |ui| {
        section_header(
            ui,
            language.text("PER-CORE LOAD", "НАГРУЗКА ПО ЯДРАМ"),
            &cores.len().to_string(),
            GREEN,
        );
        ui.add_space(14.0);

        if cores.is_empty() {
            ui.label(
                egui::RichText::new(language.text(
                    "Per-core readings are unavailable.",
                    "Данные по отдельным ядрам недоступны.",
                ))
                .size(11.0)
                .color(MUTED),
            );
            return;
        }

        ui.columns(2, |columns| {
            for (index, core) in cores.iter().enumerate() {
                let column = &mut columns[index % 2];
                let usage = core.usage_percent.clamp(0.0, 100.0);
                column.horizontal(|ui| {
                    ui.add_sized(
                        egui::vec2(48.0, 18.0),
                        egui::Label::new(
                            egui::RichText::new(if core.name.is_empty() {
                                format!("Core {}", index + 1)
                            } else {
                                core.name.clone()
                            })
                            .size(9.0)
                            .color(MUTED),
                        ),
                    );
                    let bar_width = (ui.available_width() - 42.0).max(48.0);
                    ui.add(
                        egui::ProgressBar::new(usage / 100.0)
                            .desired_width(bar_width)
                            .desired_height(6.0)
                            .fill(GREEN),
                    );
                    ui.label(
                        egui::RichText::new(format!("{usage:.0}%"))
                            .size(9.0)
                            .color(TEXT),
                    );
                });
                column.add_space(7.0);
            }
        });
    });
}

fn memory_card(ui: &mut egui::Ui, memory: &MemorySnapshot, language: Language) {
    card(ui, |ui| {
        section_header(
            ui,
            language.text("SYSTEM MEMORY", "ОПЕРАТИВНАЯ ПАМЯТЬ"),
            "RAM",
            BLUE,
        );
        ui.add_space(8.0);
        health_badge(ui, &assess_memory(memory), language);
        ui.add_space(14.0);

        let total_gib = memory.total_bytes as f64 / 1024_f64.powi(3);
        let used_gib = memory.used_bytes as f64 / 1024_f64.powi(3);
        let usage = if memory.total_bytes == 0 {
            0.0
        } else {
            (memory.used_bytes as f64 / memory.total_bytes as f64).clamp(0.0, 1.0) as f32
        };

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("{:.0}", usage * 100.0))
                    .size(36.0)
                    .strong()
                    .color(BLUE),
            );
            ui.vertical(|ui| {
                ui.add_space(7.0);
                ui.label(egui::RichText::new("%").size(14.0).color(MUTED));
                ui.label(
                    egui::RichText::new(language.text("Memory in use", "Используется"))
                        .size(10.0)
                        .color(MUTED),
                );
            });
        });
        ui.add_space(8.0);
        ui.add(
            egui::ProgressBar::new(usage)
                .desired_height(7.0)
                .fill(BLUE)
                .show_percentage(),
        );
        ui.add_space(14.0);
        ui.columns(3, |columns| {
            metric(
                &mut columns[0],
                language.text("USED / TOTAL", "ЗАНЯТО / ВСЕГО"),
                &format!(
                    "{used_gib:.1} / {total_gib:.1} {}",
                    language.text("GiB", "ГиБ")
                ),
            );
            metric(
                &mut columns[1],
                language.text("AVAILABLE", "ДОСТУПНО"),
                &if memory.total_bytes == 0 {
                    language.text("N/A", "Н/Д").to_owned()
                } else {
                    format!(
                        "{:.1} {}",
                        memory.available_bytes as f64 / 1024_f64.powi(3),
                        language.text("GiB", "ГиБ")
                    )
                },
            );
            metric(
                &mut columns[2],
                language.text("PAGE FILE", "ФАЙЛ ПОДКАЧКИ"),
                &if memory.swap_total_bytes == 0 {
                    language.text("Not configured", "Не настроен").to_owned()
                } else {
                    format!(
                        "{:.1} / {:.1} {}",
                        memory.swap_used_bytes as f64 / 1024_f64.powi(3),
                        memory.swap_total_bytes as f64 / 1024_f64.powi(3),
                        language.text("GiB", "ГиБ")
                    )
                },
            );
        });
    });
}

fn system_card(ui: &mut egui::Ui, system: &SystemInfoSnapshot, language: Language) {
    card(ui, |ui| {
        section_header(
            ui,
            language.text(
                "DEVICE & OPERATING SYSTEM",
                "КОМПЬЮТЕР И ОПЕРАЦИОННАЯ СИСТЕМА",
            ),
            "SYSTEM",
            AMBER,
        );
        ui.add_space(16.0);

        let unavailable = language.text("Unavailable", "Недоступно");
        let os_version = system
            .os_version
            .as_deref()
            .or(system.os_name.as_deref())
            .unwrap_or(unavailable);
        let uptime = format_uptime(system.uptime_seconds, language);

        ui.columns(2, |columns| {
            metric(
                &mut columns[0],
                language.text("COMPUTER NAME", "ИМЯ КОМПЬЮТЕРА"),
                system.host_name.as_deref().unwrap_or(unavailable),
            );
            columns[0].add_space(18.0);
            metric(
                &mut columns[0],
                language.text("KERNEL VERSION", "ВЕРСИЯ ЯДРА"),
                system.kernel_version.as_deref().unwrap_or(unavailable),
            );
            metric(
                &mut columns[1],
                language.text("OPERATING SYSTEM", "ОПЕРАЦИОННАЯ СИСТЕМА"),
                os_version,
            );
            columns[1].add_space(18.0);
            metric(
                &mut columns[1],
                language.text("PROCESSOR ARCHITECTURE", "АРХИТЕКТУРА ПРОЦЕССОРА"),
                system.cpu_architecture.as_deref().unwrap_or(unavailable),
            );
        });

        ui.add_space(18.0);
        metric(ui, language.text("UPTIME", "ВРЕМЯ РАБОТЫ"), &uptime);
    });
}

fn storage_section(ui: &mut egui::Ui, disks: &[DiskSnapshot], language: Language) {
    section_header(
        ui,
        language.text("STORAGE DEVICES", "НАКОПИТЕЛИ"),
        &disks.len().to_string(),
        AMBER,
    );
    ui.add_space(10.0);

    if disks.is_empty() {
        card(ui, |ui| {
            ui.label(
                egui::RichText::new(language.text(
                    "No storage devices were reported.",
                    "Сведения о накопителях недоступны.",
                ))
                .size(11.0)
                .color(MUTED),
            );
        });
        return;
    }

    let mut sorted_disks = disks.iter().collect::<Vec<_>>();
    sorted_disks.sort_by(|left, right| {
        let left_usage = if left.total_bytes == 0 {
            -1.0
        } else {
            1.0 - left.available_bytes.min(left.total_bytes) as f64 / left.total_bytes as f64
        };
        let right_usage = if right.total_bytes == 0 {
            -1.0
        } else {
            1.0 - right.available_bytes.min(right.total_bytes) as f64 / right.total_bytes as f64
        };
        right_usage.total_cmp(&left_usage)
    });

    for disk in sorted_disks {
        disk_card(ui, disk, language);
        ui.add_space(10.0);
    }
}

fn disk_card(ui: &mut egui::Ui, disk: &DiskSnapshot, language: Language) {
    card(ui, |ui| {
        let title = if disk.mount_point.is_empty() {
            disk.name.as_str()
        } else {
            disk.mount_point.as_str()
        };
        section_header(ui, title, &disk.file_system, AMBER);
        ui.add_space(8.0);
        let assessment = assess_disk(disk);
        health_badge(ui, &assessment, language);
        ui.add_space(12.0);

        if disk.total_bytes == 0 {
            ui.label(
                egui::RichText::new(language.text(
                    "Capacity information unavailable.",
                    "Информация об объёме недоступна.",
                ))
                .size(10.0)
                .color(MUTED),
            );
            return;
        }

        let available_bytes = disk.available_bytes.min(disk.total_bytes);
        let used_bytes = disk.total_bytes - available_bytes;
        let usage = used_bytes as f64 / disk.total_bytes as f64;
        let usage_color = health_status_color(assessment.status, BLUE);
        ui.add(
            egui::ProgressBar::new(usage as f32)
                .desired_height(8.0)
                .fill(usage_color)
                .show_percentage(),
        );
        ui.add_space(12.0);

        ui.columns(3, |columns| {
            metric(
                &mut columns[0],
                language.text("USED", "ЗАНЯТО"),
                &format_bytes(used_bytes, language),
            );
            metric(
                &mut columns[1],
                language.text("FREE", "СВОБОДНО"),
                &format_bytes(available_bytes, language),
            );
            metric(
                &mut columns[2],
                language.text("CAPACITY", "ЁМКОСТЬ"),
                &format_bytes(disk.total_bytes, language),
            );
        });
    });
}

fn format_bytes(bytes: u64, language: Language) -> String {
    format!(
        "{:.1} {}",
        bytes as f64 / 1024_f64.powi(3),
        language.text("GiB", "ГиБ")
    )
}

fn format_uptime(seconds: u64, language: Language) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;

    if language == Language::Russian {
        format!("{days} дн. {hours} ч. {minutes} мин.")
    } else {
        format!("{days}d {hours}h {minutes}m")
    }
}

fn memory_tools(
    ui: &mut egui::Ui,
    language: Language,
    show_clear_confirmation: &mut bool,
    cleanup_result: &Option<Result<(), String>>,
) {
    card(ui, |ui| {
        section_header(
            ui,
            language.text("MEMORY TOOLS", "ИНСТРУМЕНТЫ ПАМЯТИ"),
            "RAM",
            BLUE,
        );
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(language.text(
                "Clears only the Windows standby cache. It does not close apps or free memory actively used by them. Windows may reload cached data afterward, which can temporarily slow down the system.",
                "Очищается только кэш ожидания Windows. Приложения не закрываются, занятая ими память не освобождается. После очистки Windows может заново загружать данные из кэша, что временно замедлит систему.",
            ))
            .size(11.0)
            .color(MUTED),
        );
        ui.add_space(12.0);
        if ui
            .button(language.text(
                "Clear Windows standby cache",
                "Очистить кэш ожидания Windows",
            ))
            .clicked()
        {
            *show_clear_confirmation = true;
        }

        if let Some(result) = cleanup_result {
            ui.add_space(10.0);
            match result {
                Ok(()) => {
                    ui.colored_label(
                        GREEN,
                        language.text(
                            "Windows accepted the standby-cache cleanup request. Cached memory may be used again as needed.",
                            "Windows приняла запрос на очистку кэша ожидания. При необходимости система может снова занять освободившуюся память.",
                        ),
                    );
                }
                Err(error) => {
                    ui.colored_label(
                        RED,
                        language.text(
                            "Windows could not clear the standby cache.",
                            "Windows не удалось очистить кэш ожидания.",
                        ),
                    );
                    ui.label(
                        egui::RichText::new(localize_cleanup_error(error, language))
                            .size(10.0)
                            .color(MUTED),
                    );
                }
            }
        }
    });
}

fn localize_cleanup_error(error: &str, language: Language) -> String {
    if error.contains("SeProfileSingleProcessPrivilege is not available") {
        return language
            .text(
                "Your Windows account does not have the required privilege. Close Hardware Health, then choose Run as administrator and try again.",
                "У учётной записи Windows нет необходимого разрешения. Закройте Hardware Health, запустите его от имени администратора и повторите попытку.",
            )
            .to_owned();
    }

    if error.contains("Could not enable SeProfileSingleProcessPrivilege")
        || error.contains("Could not access the process token")
    {
        return language
            .text(
                "Hardware Health could not enable the Windows privilege needed for this action. Run the application as an administrator and try again.",
                "Hardware Health не удалось включить системное разрешение, необходимое для этой операции. Запустите приложение от имени администратора и повторите попытку.",
            )
            .to_owned();
    }

    format!(
        "{}: {error}",
        language.text("Technical details", "Технические сведения")
    )
}

fn show_clear_confirmation(ctx: &egui::Context, language: Language, is_open: &mut bool) -> bool {
    let mut open = *is_open;
    let mut confirmed = false;
    let mut cancelled = false;

    egui::Window::new(language.text(
        "Confirm standby-cache cleanup",
        "Подтвердите очистку кэша",
    ))
    .id(egui::Id::new("standby_cache_confirmation"))
    .collapsible(false)
    .resizable(false)
    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
    .open(&mut open)
    .show(ctx, |ui| {
        ui.set_max_width(420.0);
        ui.label(language.text(
            "Windows will discard cached standby pages. No applications or files will be closed or deleted. The system may become slower while cached data is loaded again. Administrator privileges may be required.",
            "Windows освободит страницы из кэша ожидания. Приложения и файлы не будут закрыты или удалены. Система может временно замедлиться, пока данные загружаются повторно. Может потребоваться запуск от имени администратора.",
        ));
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            if ui
                .button(language.text("Cancel", "Отмена"))
                .clicked()
            {
                cancelled = true;
            }
            if ui
                .button(language.text("Clear cache", "Очистить кэш"))
                .clicked()
            {
                confirmed = true;
            }
        });
    });

    if confirmed || cancelled {
        open = false;
    }
    *is_open = open;
    confirmed
}

fn gpu_section(ui: &mut egui::Ui, gpus: &[GpuSnapshot], language: Language) {
    if gpus.is_empty() {
        empty_gpu_state(ui, language);
        return;
    }

    for gpu in gpus {
        gpu_card(ui, gpu, language);
        ui.add_space(12.0);
    }
}

fn gpu_card(ui: &mut egui::Ui, gpu: &GpuSnapshot, language: Language) {
    card(ui, |ui| {
        section_header(ui, language.text("GRAPHICS", "ГРАФИКА"), "GPU", BLUE);
        ui.add_space(8.0);
        health_badge(ui, &assess_gpu(gpu), language);
        ui.add_space(14.0);

        let name = match gpu.name.as_str() {
            "GPU telemetry unavailable" => {
                language.text("GPU telemetry unavailable", "Телеметрия GPU недоступна")
            }
            "NVIDIA GPU not detected" => {
                language.text("NVIDIA GPU not detected", "Видеокарта NVIDIA не найдена")
            }
            _ => &gpu.name,
        };
        ui.label(egui::RichText::new(name).size(14.0).strong().color(TEXT));
        ui.label(egui::RichText::new(&gpu.vendor).size(11.0).color(MUTED));
        ui.add_space(14.0);

        if let Some(usage) = gpu.utilization_percent {
            let usage = usage.min(100);
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(format!("{usage}"))
                        .size(42.0)
                        .strong()
                        .color(BLUE),
                );
                ui.vertical(|ui| {
                    ui.add_space(9.0);
                    ui.label(egui::RichText::new("%").size(15.0).color(MUTED));
                    ui.label(
                        egui::RichText::new(language.text("Graphics load", "Загрузка GPU"))
                            .size(10.0)
                            .color(MUTED),
                    );
                });
            });
            ui.add_space(8.0);
            ui.add(
                egui::ProgressBar::new(usage as f32 / 100.0)
                    .desired_height(7.0)
                    .fill(BLUE)
                    .show_percentage(),
            );
        } else {
            ui.label(
                egui::RichText::new(
                    language.text("Telemetry unavailable", "Телеметрия недоступна"),
                )
                .size(13.0)
                .color(MUTED),
            );
        }

        ui.add_space(18.0);
        ui.columns(2, |columns| {
            metric(
                &mut columns[0],
                language.text("TEMPERATURE", "ТЕМПЕРАТУРА"),
                &gpu.temperature_c
                    .map(|value| format!("{value} °C"))
                    .unwrap_or_else(|| language.text("N/A", "Н/Д").to_owned()),
            );
            columns[0].add_space(16.0);
            metric(
                &mut columns[0],
                language.text("VRAM", "ВИДЕОПАМЯТЬ"),
                &match (gpu.memory_used_mib, gpu.memory_total_mib) {
                    (Some(used), Some(total)) => format!(
                        "{:.1}/{:.1} {}",
                        used as f64 / 1024.0,
                        total as f64 / 1024.0,
                        language.text("GiB", "ГиБ")
                    ),
                    _ => language.text("N/A", "Н/Д").to_owned(),
                },
            );
            metric(
                &mut columns[1],
                language.text("POWER", "МОЩНОСТЬ"),
                &gpu.power_watts
                    .map(|value| format!("{value:.0} W"))
                    .unwrap_or_else(|| language.text("N/A", "Н/Д").to_owned()),
            );
            columns[1].add_space(16.0);
            metric(
                &mut columns[1],
                language.text("VENDOR", "ПРОИЗВОДИТЕЛЬ"),
                &if gpu.vendor == "Unknown" {
                    language.text("Unknown", "Неизвестен").to_owned()
                } else {
                    gpu.vendor.clone()
                },
            );
        });

        if let (Some(used), Some(total)) = (gpu.memory_used_mib, gpu.memory_total_mib) {
            if total > 0 {
                let usage = (used as f64 / total as f64).clamp(0.0, 1.0) as f32;
                let vram_assessment = assess_gpu_memory(gpu);
                let color = health_status_color(vram_assessment.status, BLUE);
                ui.add_space(12.0);
                ui.label(
                    egui::RichText::new(format!(
                        "{}: {:.0}%",
                        language.text("VRAM LOAD", "ЗАГРУЗКА ВИДЕОПАМЯТИ"),
                        usage * 100.0
                    ))
                    .size(9.0)
                    .color(MUTED),
                );
                ui.add(
                    egui::ProgressBar::new(usage)
                        .desired_height(6.0)
                        .fill(color),
                );
                ui.add_space(8.0);
                health_badge(ui, &vram_assessment, language);
            }
        }

        if let Some(reason) = &gpu.unavailable_reason {
            ui.add_space(12.0);
            ui.label(
                egui::RichText::new(localize_gpu_reason(reason, language))
                    .size(10.0)
                    .color(MUTED),
            );
        }
    });
}

fn empty_gpu_state(ui: &mut egui::Ui, language: Language) {
    card(ui, |ui| {
        section_header(ui, language.text("GRAPHICS", "ГРАФИКА"), "GPU", BLUE);
        ui.add_space(12.0);
        ui.label(
            egui::RichText::new(language.text(
                "No graphics telemetry was reported.",
                "Данные телеметрии видеокарты отсутствуют.",
            ))
            .size(12.0)
            .color(MUTED),
        );
    });
}

fn localize_gpu_reason(reason: &str, language: Language) -> String {
    match reason {
        "NVML was not initialized. NVIDIA telemetry requires a compatible NVIDIA driver; AMD/Intel adapters are not integrated yet." =>
            language.text(
                "NVML is not initialized. NVIDIA telemetry requires a compatible driver; AMD/Intel adapters are not supported yet.",
                "NVML не запущен. Для телеметрии NVIDIA нужен совместимый драйвер; адаптеры AMD/Intel пока не поддерживаются.",
            ).to_owned(),
        "NVML is available but did not report a GPU." => language.text(
            "NVML доступен, но видеокарта не обнаружена.",
            "NVML is available, but no GPU was detected.",
        ).to_owned(),
        _ => reason.to_owned(),
    }
}

fn card(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(CARD)
        .stroke(egui::Stroke::new(1.0_f32, BORDER))
        .rounding(egui::Rounding::same(11.0))
        .inner_margin(18.0)
        .show(ui, content);
}

fn section_header(ui: &mut egui::Ui, category: &str, label: &str, accent: egui::Color32) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(category)
                .size(9.0)
                .strong()
                .color(MUTED)
                .extra_letter_spacing(1.5),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(egui::RichText::new(label).size(10.0).strong().color(accent));
        });
    });
}

fn health_status_color(status: HealthStatus, normal: egui::Color32) -> egui::Color32 {
    match status {
        HealthStatus::Good => normal,
        HealthStatus::Warning => AMBER,
        HealthStatus::Critical => RED,
        HealthStatus::Unknown => MUTED,
    }
}

fn health_badge(ui: &mut egui::Ui, assessment: &HealthAssessment, language: Language) {
    let (label, color) = match assessment.status {
        HealthStatus::Good => (language.text("GOOD", "НОРМА"), GREEN),
        HealthStatus::Warning => (language.text("WARNING", "ВНИМАНИЕ"), AMBER),
        HealthStatus::Critical => (language.text("CRITICAL", "КРИТИЧНО"), RED),
        HealthStatus::Unknown => (language.text("UNKNOWN", "НЕИЗВЕСТНО"), MUTED),
    };

    egui::Frame::none()
        .fill(egui::Color32::from_rgba_unmultiplied(
            color.r(),
            color.g(),
            color.b(),
            24,
        ))
        .stroke(egui::Stroke::new(1.0_f32, color))
        .rounding(egui::Rounding::same(6.0))
        .inner_margin(egui::Margin::symmetric(8.0, 4.0))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(label).size(9.0).strong().color(color));
        });

    if let Some(score) = assessment.score {
        ui.label(
            egui::RichText::new(format!(
                "{}: {score}/100",
                language.text("Thermal score", "Термооценка")
            ))
            .size(10.0)
            .color(MUTED),
        );
    }

    let explanation = match assessment.explanation {
        "Temperature sensor unavailable; physical wear cannot be inferred." => language.text(
            "CPU temperature sensor unavailable; hardware wear cannot be inferred.",
            "Датчик температуры CPU недоступен; износ оборудования определить нельзя.",
        ),
        "GPU temperature sensor unavailable." => language.text(
            "GPU temperature sensor unavailable.",
            "Датчик температуры GPU недоступен.",
        ),
        "Very high reported CPU temperature." | "Very high reported GPU temperature." => language
            .text(
                "Very high reported temperature.",
                "Зафиксирована критически высокая температура.",
            ),
        "High reported CPU temperature." | "High reported GPU temperature." => language.text(
            "High reported temperature.",
            "Зафиксирована высокая температура.",
        ),
        "No thermal concern from the current reading." => language.text(
            "No thermal concern in the current reading.",
            "Текущая температура в норме.",
        ),
        "Memory capacity information is unavailable." => language.text(
            "Memory capacity information is unavailable.",
            "Информация об объёме памяти недоступна.",
        ),
        "Very little memory is available." => language.text(
            "Very little memory is available.",
            "Свободной оперативной памяти почти не осталось.",
        ),
        "Memory availability is low." => language.text(
            "Memory availability is low.",
            "Доступно мало оперативной памяти.",
        ),
        "Memory availability is normal." => language.text(
            "Memory availability is normal.",
            "Доступный объём оперативной памяти в норме.",
        ),
        "Storage capacity information is unavailable." => language.text(
            "Storage capacity information is unavailable.",
            "Информация об объёме накопителя недоступна.",
        ),
        "Very little storage space is free." => language.text(
            "Very little storage space is free.",
            "На накопителе почти не осталось свободного места.",
        ),
        "Storage space is running low." => language.text(
            "Storage space is running low.",
            "Свободное место на накопителе заканчивается.",
        ),
        "Storage space is sufficient." => language.text(
            "Storage space is sufficient.",
            "Свободного места на накопителе достаточно.",
        ),
        "GPU memory telemetry is unavailable." => language.text(
            "GPU memory telemetry is unavailable.",
            "Данные о видеопамяти недоступны.",
        ),
        "GPU memory is almost full." => language.text(
            "GPU memory is almost full.",
            "Видеопамять почти полностью занята.",
        ),
        "GPU memory use is high." => language.text(
            "GPU memory use is high.",
            "Высокое использование видеопамяти.",
        ),
        "GPU memory use is normal." => language.text(
            "GPU memory use is normal.",
            "Использование видеопамяти в норме.",
        ),
        text => text,
    };
    ui.label(egui::RichText::new(explanation).size(9.0).color(MUTED));
}

fn metric(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(label).size(9.0).strong().color(MUTED));
        ui.add_space(4.0);
        ui.label(egui::RichText::new(value).size(13.0).strong().color(TEXT));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_summary_excludes_computer_name_and_storage_paths() {
        let dashboard = Dashboard::new(SystemSnapshot {
            system: SystemInfoSnapshot {
                host_name: Some("private-workstation".into()),
                os_name: Some("Windows".into()),
                ..Default::default()
            },
            disks: vec![DiskSnapshot {
                mount_point: "C:\\Users\\private".into(),
                total_bytes: 100 * 1024 * 1024 * 1024,
                available_bytes: 50 * 1024 * 1024 * 1024,
                ..Default::default()
            }],
            ..SystemSnapshot::default()
        });

        let summary = dashboard.diagnostic_summary();
        assert!(!summary.contains("private-workstation"));
        assert!(!summary.contains("C:\\Users\\private"));
        assert!(summary.contains("Review this summary before sharing."));
    }

    #[test]
    fn telemetry_history_keeps_only_the_latest_sixty_samples() {
        let initial = SystemSnapshot::default();
        let initial_time = initial.captured_at;
        let mut dashboard = Dashboard::new(initial);

        for usage in 0..65 {
            let snapshot = SystemSnapshot {
                captured_at: initial_time + chrono::Duration::seconds((usage + 1) * 2),
                cpu: CpuSnapshot {
                    usage_percent: usage as f32,
                    ..Default::default()
                },
                ..SystemSnapshot::default()
            };
            dashboard.update_snapshot(snapshot);
        }

        assert_eq!(dashboard.history.len(), 60);
        assert_eq!(dashboard.history.front().unwrap().cpu, 5.0);
        assert_eq!(dashboard.history.back().unwrap().cpu, 64.0);
    }
}
