use eframe::egui::{self, Align2, Color32, FontId, RichText, Sense, Stroke, Vec2};
use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const CONFIG_DIR: &str = "/home/.config/BobcatTunnel";
const TOKEN_FILE: &str = "/home/.config/BobcatTunnel/token.txt";
const LOGS_DIR: &str = "/home/.config/BobcatTunnel/logs";

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Main,
    Settings,
    Token,
    Logs,
}

struct App {
    page: Page,
    tunnel_on: bool,
    token: String,
    show_token: bool,
    logs: Arc<Mutex<Vec<String>>>,
    child_process: Option<Child>,
}

impl Default for App {
    fn default() -> Self {
        // Создаём директории при старте
        fs::create_dir_all(LOGS_DIR).ok();
        fs::create_dir_all(CONFIG_DIR).ok();

        // Читаем токен
        let token = fs::read_to_string(TOKEN_FILE)
            .unwrap_or_default()
            .trim()
            .to_string();

        let mut logs = vec!["Приложение запущено".to_owned()];
        if token.is_empty() {
            logs.push("Вставьте токен ( получить можно в @fptn_bot )".to_string());
        } else {
            logs.push("Токен загружен успешно".to_string());
        }

        Self {
            page: Page::Main,
            tunnel_on: false,
            token,
            show_token: false,
            logs: Arc::new(Mutex::new(logs)),
            child_process: None,
        }
    }
}

impl App {
    fn log(&self, msg: impl Into<String>) {
        if let Ok(mut l) = self.logs.lock() {
            l.push(msg.into());
        }
    }

    fn set_tunnel(&mut self, on: bool) {
        if on {
            if self.token.is_empty() {
                self.log("Ошибка: Токен не задан. Вставьте токен ( получить можно в @fptn_bot )");
                return;
            }

            // Генерация имени файла лога
            let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
            let secs = now.as_secs();
            let datetime = chrono::DateTime::from_timestamp(secs as i64, 0)
                .unwrap_or_else(|| chrono::DateTime::from_timestamp(0, 0).unwrap());
            let log_filename = format!(
                "{}/tunnellog_{}_{}.txt",
                LOGS_DIR,
                datetime.format("%H_%M_%S"),
                datetime.format("%Y-%m-%d")
            );

            // Запуск процесса
            let mut cmd = Command::new("fptn-client-cli");
            cmd.arg(format!("--access-token={}", self.token));
            cmd.stdout(Stdio::piped());
            cmd.stderr(Stdio::piped());

            match cmd.spawn() {
                Ok(mut child) => {
                    self.log(format!("Туннель запущен. Лог: {}", log_filename));

                    let stdout = child.stdout.take();
                    let stderr = child.stderr.take();
                    let log_path = log_filename.clone();
                    let logs_handle = self.logs.clone();

                    thread::spawn(move || {
                        let mut file = OpenOptions::new()
                            .create(true)
                            .append(true)
                            .open(&log_path)
                            .expect("Не удалось открыть файл лога");

                        if let Some(out) = stdout {
                            let reader = BufReader::new(out);
                            for line in reader.lines().flatten() {
                                let _ = writeln!(file, "[STDOUT] {}", line);
                                if let Ok(mut l) = logs_handle.lock() {
                                    l.push(format!("[STDOUT] {}", line));
                                }
                            }
                        }
                        if let Some(err) = stderr {
                            let reader = BufReader::new(err);
                            for line in reader.lines().flatten() {
                                let _ = writeln!(file, "[STDERR] {}", line);
                                if let Ok(mut l) = logs_handle.lock() {
                                    l.push(format!("[STDERR] {}", line));
                                }
                            }
                        }
                    });

                    self.child_process = Some(child);
                    self.tunnel_on = true;
                }
                Err(e) => {
                    self.log(format!("Ошибка запуска fptn-client-cli: {}", e));
                    self.tunnel_on = false;
                }
            }
        } else {
            if let Some(mut child) = self.child_process.take() {
                let _ = child.kill();
                let _ = child.wait();
                self.log("Туннель выключен");
            }
            self.tunnel_on = false;
        }
    }

    fn nav_button(&mut self, ui: &mut egui::Ui, label: &str, page: Page) {
        // В egui 0.29: .corner_radius() вместо .rounding()
        let btn = egui::Button::new(RichText::new(label).size(18.0))
            .selected(self.page == page)
            .min_size(Vec2::new(160.0, 56.0))
            .rounding(12.0);
        if ui.add(btn).clicked() {
            self.page = page;
        }
        ui.add_space(24.0);
    }

    fn main_page(&mut self, ui: &mut egui::Ui) {
        let size = 360.0;
        let avail = ui.available_size();
        ui.add_space(((avail.y - size) / 2.0).max(0.0));

        ui.vertical_centered(|ui| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
            let center = rect.center();
            let radius = size / 2.0;

            let inside = resp
                .interact_pointer_pos()
                .or(resp.hover_pos())
                .map_or(false, |p| p.distance(center) <= radius);

            let (base, text) = if self.tunnel_on {
                (Color32::from_rgb(255, 0, 0), "ВЫКЛЮЧИТЬ")
            } else {
                (Color32::from_rgb(0, 170, 60), "ВКЛЮЧИТЬ")
            };
            let fill = if resp.hovered() && inside {
                base.gamma_multiply(0.85)
            } else {
                base
            };

            let painter = ui.painter();
            // В egui 0.29 Stroke::new принимает impl Into<Stroke>
            painter.circle(center, radius, fill, Stroke::new(2.0_f32, Color32::WHITE));
            painter.text(
                center,
                Align2::CENTER_CENTER,
                text,
                FontId::proportional(40.0),
                Color32::WHITE,
            );

            if resp.clicked() && inside {
                let new_state = !self.tunnel_on;
                self.set_tunnel(new_state);
            }
        });
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        ui.heading("Настройки");
        ui.separator();
        ui.label("Здесь будут параметры туннеля.");
    }

    fn token_page(&mut self, ui: &mut egui::Ui) {
        ui.heading("Токен");
        ui.separator();
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.token)
                    .password(!self.show_token)
                    .desired_width(320.0)
                    .hint_text("Вставьте токен"),
            );
            ui.checkbox(&mut self.show_token, "Показать");
        });
        if ui.button("Сохранить").clicked() {
            if let Err(e) = fs::write(TOKEN_FILE, &self.token) {
                self.log(format!("Ошибка сохранения токена: {}", e));
            } else {
                self.log("Токен успешно сохранён");
            }
        }
    }

    fn logs_page(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Логи");
            if ui.button("Очистить").clicked() {
                if let Ok(mut l) = self.logs.lock() {
                    l.clear();
                }
            }
        });
        ui.separator();
        egui::ScrollArea::vertical()
            .stick_to_bottom(true)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Ok(logs) = self.logs.lock() {
                    for line in logs.iter() {
                        ui.monospace(line);
                    }
                }
            });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::SidePanel::left("nav")
            .resizable(false)
            .exact_width(200.0)
            .show(ctx, |ui| {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    self.nav_button(ui, "Настройки", Page::Settings);
                    self.nav_button(ui, "Токен", Page::Token);
                    self.nav_button(ui, "Логи", Page::Logs);
                    self.nav_button(ui, "Главное окно", Page::Main);
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| match self.page {
            Page::Main => self.main_page(ui),
            Page::Settings => self.settings_page(ui),
            Page::Token => self.token_page(ui),
            Page::Logs => self.logs_page(ui),
        });

        // Перерисовываем интерфейс, чтобы логи обновлялись в реальном времени
        ctx.request_repaint();
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([800.0, 600.0])
            .with_min_inner_size([640.0, 480.0]),
        ..Default::default()
    };
    eframe::run_native(
        // Заголовок окна с версией — это часть title bar, а не текст внутри окна
        &format!("Bobcat Tunnel v{VERSION}"),
        options,
        Box::new(|_cc| Ok(Box::new(App::default()))),
    )
}
