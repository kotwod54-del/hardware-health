#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use hh_platform::HardwareMonitor;
use hh_ui::Dashboard;

const INITIAL_WINDOW_SIZE: [f32; 2] = [1180.0, 720.0];

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt().with_env_filter("info").init();

    let mut monitor = HardwareMonitor::new();
    let initial_snapshot = monitor.refresh();

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Hardware Health / Мониторинг системы")
            .with_inner_size(INITIAL_WINDOW_SIZE)
            .with_min_inner_size([850.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Hardware Health",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(MonitorApp {
                monitor,
                dashboard: Dashboard::new(initial_snapshot),
                last_refresh: std::time::Instant::now(),
                window_centered: false,
            }))
        }),
    )
}

struct MonitorApp {
    monitor: HardwareMonitor,
    dashboard: Dashboard,
    last_refresh: std::time::Instant,
    window_centered: bool,
}

impl MonitorApp {
    fn center_window_once(&mut self, ctx: &eframe::egui::Context) {
        if self.window_centered {
            return;
        }

        let (monitor_size, outer_size) = ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.monitor_size,
                viewport.outer_rect.map(|rect| rect.size()),
            )
        });
        let Some(monitor_size) = monitor_size else {
            return;
        };
        let window_size = outer_size.unwrap_or_else(|| {
            eframe::egui::vec2(INITIAL_WINDOW_SIZE[0], INITIAL_WINDOW_SIZE[1])
        });
        let position = eframe::egui::pos2(
            ((monitor_size.x - window_size.x) * 0.5).max(0.0),
            ((monitor_size.y - window_size.y) * 0.5).max(0.0),
        );

        ctx.send_viewport_cmd(eframe::egui::ViewportCommand::OuterPosition(position));
        self.window_centered = true;
    }
}

impl eframe::App for MonitorApp {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        self.center_window_once(ctx);

        if self.last_refresh.elapsed() >= std::time::Duration::from_secs(2) {
            let snapshot = self.monitor.refresh();
            self.dashboard.update_snapshot(snapshot);
            self.last_refresh = std::time::Instant::now();
        }
        eframe::App::update(&mut self.dashboard, ctx, _frame);
        if self.dashboard.take_refresh_request() {
            let snapshot = self.monitor.refresh();
            self.dashboard.update_snapshot(snapshot);
            self.last_refresh = std::time::Instant::now();
        }
        if self.dashboard.take_clear_standby_request() {
            self.dashboard
                .set_cleanup_result(hh_platform::clear_standby_cache());
            let snapshot = self.monitor.refresh();
            self.dashboard.update_snapshot(snapshot);
            self.last_refresh = std::time::Instant::now();
        }
    }
}
