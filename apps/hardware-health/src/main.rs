use hh_platform::HardwareMonitor;
use hh_ui::Dashboard;

fn main() -> eframe::Result<()> {
    tracing_subscriber::fmt().with_env_filter("info").init();

    let mut monitor = HardwareMonitor::new();
    let initial_snapshot = monitor.refresh();

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Hardware Health / Мониторинг системы")
            .with_inner_size([1180.0, 720.0])
            .with_min_inner_size([850.0, 600.0])
            .with_maximized(true),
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
            }))
        }),
    )
}

struct MonitorApp {
    monitor: HardwareMonitor,
    dashboard: Dashboard,
    last_refresh: std::time::Instant,
}

impl eframe::App for MonitorApp {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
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
