#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

fn api_url() -> String { std::env::var("QUEUE_API_URL").unwrap_or_else(|_| "http://127.0.0.1:3000".into()) }
fn server_endpoint() -> String { std::env::var("FIVEM_SERVER").unwrap_or_else(|_| "127.0.0.1:30120".into()) }
fn manifest_url() -> String {
    std::env::var("LAUNCHER_RP_UPDATE_MANIFEST_URL").ok()
        .or_else(|| option_env!("LAUNCHER_RP_UPDATE_MANIFEST_URL").map(str::to_owned))
        .unwrap_or_default()
}

#[derive(Clone, Deserialize)]
struct UpdateManifest {
    version: String,
    installer_url: String,
    #[serde(default)]
    launcher_url: Option<String>,
    sha256: String,
    #[serde(default)]
    launcher_sha256: Option<String>,
    #[serde(default)]
    notes: String,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueState {
    status: String,
    position: Option<usize>,
    queue_size: Option<usize>,
    expires_at: Option<u64>,
}

#[derive(Serialize)]
struct JoinRequest<'a> {
    license: &'a str,
}

struct Launcher {
    license: String,
    device_id: Option<String>,
    state: QueueState,
    message: String,
    next_poll: Instant,
    busy: bool,
    update: Option<UpdateManifest>,
    update_message: String,
    update_busy: bool,
    api_online: Option<bool>,
    next_health_check: Instant,
}

impl Default for Launcher {
    fn default() -> Self {
        Self {
            license: String::new(),
            device_id: load_or_create_device_id(),
            state: QueueState::default(),
            message: "Informe sua licença FiveM para entrar na fila.".into(),
            next_poll: Instant::now(),
            busy: false,
            update: None,
            update_message: "Atualizações serão publicadas pelo GitHub Releases.".into(),
            update_busy: false,
            api_online: None,
            next_health_check: Instant::now(),
        }
    }
}

// Identificador aleatório da instalação: não lê nem deriva de dados do hardware.
// Ele permanece apenas local até haver consentimento e uma integração de backend.
fn load_or_create_device_id() -> Option<String> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("APPDATA"))
        .map(PathBuf::from)?;
    let dir = base.join("LauncherRP");
    let file = dir.join("device-id.txt");
    if let Ok(value) = std::fs::read_to_string(&file) {
        let value = value.trim();
        if uuid::Uuid::parse_str(value).is_ok() { return Some(value.to_owned()); }
    }
    let id = uuid::Uuid::new_v4().to_string();
    std::fs::create_dir_all(&dir).ok()?;
    std::fs::write(file, &id).ok()?;
    Some(id)
}

impl Launcher {
    fn poll(&mut self) {
        if self.license.trim().is_empty() || Instant::now() < self.next_poll { return; }
        self.next_poll = Instant::now() + Duration::from_millis(1500);
        let url = format!("{}/api/queue/{}", api_url(), self.license.trim());
        let result = ureq::get(&url).call().map_err(|e| e.to_string())
            .and_then(|r| r.into_json::<QueueState>().map_err(|e| e.to_string()));
        match result {
            Ok(state) => self.state = state,
            Err(_) => self.message = "Não foi possível atualizar a fila. Verifique sua conexão.".into(),
        }
    }

    fn check_api(&mut self) {
        if Instant::now() < self.next_health_check { return; }
        self.next_health_check = Instant::now() + Duration::from_secs(5);
        let result = ureq::get(&format!("{}/api/health", api_url()))
            .timeout(Duration::from_secs(2))
            .call()
            .ok()
            .and_then(|r| r.into_json::<serde_json::Value>().ok());
        self.api_online = Some(result.is_some_and(|v| v["ok"] == true));
    }

    fn join_queue(&mut self) {
        let license = self.license.trim().to_lowercase();
        if !valid_license(&license) {
            self.message = "Digite uma licença FiveM válida (license: + 32 caracteres hexadecimais).".into();
            return;
        }
        self.busy = true;
        let result = ureq::post(&format!("{}/api/queue", api_url()))
            .send_json(JoinRequest { license: &license })
            .map_err(|e| e.to_string())
            .and_then(|r| r.into_json::<QueueState>().map_err(|e| e.to_string()));
        self.busy = false;
        match result {
            Ok(state) => {
                self.state = state;
                self.license = license;
                self.message = "Pedido de entrada enviado.".into();
                self.next_poll = Instant::now();
            }
            Err(_) => self.message = "Não consegui acessar a fila. Confira se a API está rodando.".into(),
        }
    }

    fn cancel(&mut self) {
        let url = format!("{}/api/queue/{}", api_url(), self.license.trim());
        let _ = ureq::delete(&url).call();
        self.state = QueueState::default();
        self.message = "Você saiu da fila.".into();
    }

    fn check_update(&mut self) {
        let url = manifest_url();
        if url.is_empty() {
            self.update_message = "Defina LAUNCHER_RP_UPDATE_MANIFEST_URL na compilação do launcher.".into();
            return;
        }
        self.update_busy = true;
        let result = ureq::get(&url).call().map_err(|e| e.to_string())
            .and_then(|r| r.into_json::<UpdateManifest>().map_err(|e| e.to_string()));
        self.update_busy = false;
        match result {
            Ok(update) if is_newer(&update.version, env!("CARGO_PKG_VERSION")) => {
                self.update_message = format!("Versão {} disponível.", update.version);
                self.update = Some(update);
            }
            Ok(_) => { self.update = None; self.update_message = "Você já está usando a versão mais recente.".into(); }
            Err(e) => self.update_message = format!("Não consegui verificar atualizações: {e}"),
        }
    }

    fn install_update(&mut self) {
        let Some(update) = self.update.clone() else { return; };
        self.update_busy = true;
        self.update_message = "Baixando e verificando a atualização...".into();
        let result = (|| -> Result<PathBuf, String> {
            if update.version.is_empty() || update.version.chars().any(|c| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')) {
                return Err("A versão informada pelo manifesto é inválida.".into());
            }
            let download_url = update.launcher_url.as_deref().unwrap_or(&update.installer_url);
            let response = ureq::get(download_url).call().map_err(|e| e.to_string())?;
            let mut bytes = Vec::new();
            response.into_reader().take(512 * 1024 * 1024).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            if bytes.is_empty() || bytes.len() as u64 >= 512 * 1024 * 1024 { return Err("O arquivo da atualização está vazio ou excede 512 MB.".into()); }
            let digest = format!("{:x}", Sha256::digest(&bytes));
            let expected = if update.launcher_url.is_some() { update.launcher_sha256.as_deref().unwrap_or(&update.sha256) } else { &update.sha256 };
            if !digest.eq_ignore_ascii_case(expected) { return Err("A verificação SHA-256 falhou. Atualização descartada.".into()); }
            let base = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("APPDATA"))
                .map(PathBuf::from).ok_or("Não encontrei a pasta de dados do usuário.")?;
            let dir = base.join("LauncherRP").join("versions").join(&update.version);
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let path = dir.join("LauncherRP.exe");
            let staging = dir.join("LauncherRP.exe.download");
            std::fs::write(&staging, bytes).map_err(|e| e.to_string())?;
            if path.exists() { std::fs::remove_file(&path).map_err(|e| e.to_string())?; }
            std::fs::rename(&staging, &path).map_err(|e| e.to_string())?;
            std::fs::write(base.join("LauncherRP").join("current-version.txt"), &update.version).map_err(|e| e.to_string())?;
            Ok(path)
        })();
        self.update_busy = false;
        match result {
            Ok(path) => match Command::new(&path).spawn() {
                Ok(_) => std::process::exit(0),
                Err(e) => {
                    if let Some(base) = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("APPDATA")).map(PathBuf::from) {
                        let _ = std::fs::remove_file(base.join("LauncherRP").join("current-version.txt"));
                    }
                    self.update_message = format!("Atualização baixada, mas não consegui reiniciar o launcher: {e}");
                }
            },
            Err(e) => self.update_message = format!("Falha na atualização: {e}"),
        }
    }
}

fn launch_staged_update() -> bool {
    let Some(base) = std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("APPDATA")).map(PathBuf::from) else { return false; };
    let root = base.join("LauncherRP");
    let Ok(version) = std::fs::read_to_string(root.join("current-version.txt")) else { return false; };
    let version = version.trim();
    if !is_newer(version, env!("CARGO_PKG_VERSION")) || version.chars().any(|c| !(c.is_ascii_alphanumeric() || c == '.' || c == '-')) { return false; }
    let target = root.join("versions").join(version).join("LauncherRP.exe");
    if !target.is_file() { return false; }
    let same_executable = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok())
        == target.canonicalize().ok();
    if same_executable { return false; }
    Command::new(target).spawn().is_ok()
}

fn is_newer(candidate: &str, current: &str) -> bool {
    fn parts(v: &str) -> Option<[u64; 3]> {
        let mut it = v.trim_start_matches('v').split('.');
        let parsed = [it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.split('-').next()?.parse().ok()?];
        Some(parsed)
    }
    matches!((parts(candidate), parts(current)), (Some(a), Some(b)) if a > b)
}

fn valid_license(value: &str) -> bool {
    value.strip_prefix("license:").is_some_and(|hex| hex.len() == 32 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
}

impl eframe::App for Launcher {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll();
        self.check_api();
        ui.ctx().request_repaint_after(Duration::from_millis(250));
        let bg = egui::Color32::from_rgb(15, 20, 23);
        let panel = egui::Color32::from_rgb(27, 34, 38);
        let stroke = egui::Color32::from_rgb(48, 62, 67);
        let muted = egui::Color32::from_rgb(152, 168, 174);
        let accent = egui::Color32::from_rgb(87, 222, 199);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bg).inner_margin(egui::Margin::same(18))).show(ui, |ui| {
            ui.set_max_width(780.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("●").size(13.0).strong().color(egui::Color32::from_rgb(87, 222, 199)));
                ui.label(egui::RichText::new("LAUNCHER RP").size(16.0).strong().color(egui::Color32::WHITE));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (label, color) = match self.api_online {
                        Some(true) => ("API CONECTADA", accent),
                        Some(false) => ("API OFFLINE", egui::Color32::from_rgb(239, 116, 107)),
                        None => ("VERIFICANDO API", muted),
                    };
                    ui.label(egui::RichText::new(format!("●  {label}")).size(10.0).strong().color(color));
                });
            });
            ui.add_space(12.0);

            // Banner ilustrado em egui: skyline simples, sem depender de imagem externa.
            let banner_size = egui::vec2(ui.available_width(), 142.0);
            let (banner, _) = ui.allocate_exact_size(banner_size, egui::Sense::hover());
            let painter = ui.painter_at(banner);
            for band in 0..10 {
                let y0 = banner.top() + banner.height() * band as f32 / 10.0;
                let y1 = banner.top() + banner.height() * (band + 1) as f32 / 10.0;
                let t = band as u8;
                painter.rect_filled(egui::Rect::from_min_max(egui::pos2(banner.left(), y0), egui::pos2(banner.right(), y1)), 0.0, egui::Color32::from_rgb(22 + t, 43 + t * 2, 52 + t * 2));
            }
            painter.circle_filled(egui::pos2(banner.right() - 88.0, banner.top() + 39.0), 19.0, egui::Color32::from_rgb(239, 170, 126));
            let skyline = [(0.04, 0.52, 0.10), (0.16, 0.35, 0.09), (0.27, 0.44, 0.11), (0.42, 0.25, 0.10), (0.56, 0.38, 0.09), (0.68, 0.18, 0.12), (0.83, 0.42, 0.11), (0.94, 0.30, 0.09)];
            for (x, top, width) in skyline {
                let left = banner.left() + banner.width() * x;
                let right = left + banner.width() * width;
                let y = banner.top() + banner.height() * top;
                painter.rect_filled(egui::Rect::from_min_max(egui::pos2(left, y), egui::pos2(right, banner.bottom())), 2.0, egui::Color32::from_rgb(20, 31, 36));
                for row in 0..4 {
                    for col in 0..2 {
                        let wx = left + 7.0 + col as f32 * 12.0;
                        let wy = y + 8.0 + row as f32 * 13.0;
                        if wx + 4.0 < right { painter.rect_filled(egui::Rect::from_min_size(egui::pos2(wx, wy), egui::vec2(4.0, 5.0)), 0.5, egui::Color32::from_rgb(90, 144, 145)); }
                    }
                }
            }
            let text_backdrop = egui::Rect::from_min_max(
                banner.left_top(),
                egui::pos2(banner.left() + banner.width() * 0.58, banner.bottom()),
            );
            painter.rect_filled(text_backdrop, 11.0, egui::Color32::from_black_alpha(115));
            painter.rect_filled(banner, 11.0, egui::Color32::TRANSPARENT);
            painter.text(egui::pos2(banner.left() + 24.0, banner.top() + 26.0), egui::Align2::LEFT_TOP, "BEM-VINDO À CIDADE", egui::FontId::proportional(10.0), accent);
            painter.text(egui::pos2(banner.left() + 24.0, banner.top() + 48.0), egui::Align2::LEFT_TOP, "Sua próxima história começa aqui.", egui::FontId::proportional(24.0), egui::Color32::WHITE);
            painter.text(egui::pos2(banner.left() + 25.0, banner.top() + 82.0), egui::Align2::LEFT_TOP, "Acompanhe a fila e conecte-se pelo launcher.", egui::FontId::proportional(11.0), egui::Color32::from_rgb(211, 222, 223));
            ui.add_space(12.0);

            ui.columns(4, |cols| {
                let api_value = match self.api_online { Some(true) => "ONLINE", Some(false) => "OFFLINE", None => "—" };
                let queue_value = match self.state.status.as_str() { "waiting" => format!("#{}", self.state.position.unwrap_or(0)), "ready" => "SUA VEZ".into(), "expired" => "EXPIRADA".into(), _ => "—".into() };
                let cards = [
                    ("SERVIÇO", api_value, "API da fila", self.api_online == Some(true)),
                    ("FILA", queue_value.as_str(), "Sua posição", false),
                    ("JOGADORES", "—", "Dados indisponíveis", false),
                    ("PING", "—", "Ainda não medido", false),
                ];
                for i in 0..4 {
                    egui::Frame::new().fill(panel).stroke(egui::Stroke::new(1.0, stroke)).corner_radius(9).inner_margin(egui::Margin::same(11)).show(&mut cols[i], |ui| {
                        ui.label(egui::RichText::new(cards[i].0).size(9.0).strong().color(muted));
                        ui.label(egui::RichText::new(cards[i].1).size(17.0).strong().color(if cards[i].3 { accent } else { egui::Color32::WHITE }));
                        ui.label(egui::RichText::new(cards[i].2).size(9.0).color(muted));
                    });
                }
            });
            ui.add_space(12.0);

            egui::Frame::new().fill(panel).stroke(egui::Stroke::new(1.0, stroke)).corner_radius(10).inner_margin(egui::Margin::same(15)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("ACESSO AO SERVIDOR").size(9.0).strong().color(muted));
                        ui.heading(egui::RichText::new("Entre na fila").size(19.0).strong());
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new("VAGA DE 5 MINUTOS AO CHEGAR SUA VEZ").size(9.0).strong().color(accent));
                    });
                });
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.license).hint_text("license:••••••••••••••••••••••••••••••••").desired_width(ui.available_width() - 150.0));
                    if ui.add_enabled(!self.busy, egui::Button::new(egui::RichText::new("ENTRAR NA FILA").strong().color(egui::Color32::from_rgb(12, 24, 25))).fill(accent).min_size(egui::vec2(140.0, 34.0))).clicked() { self.join_queue(); }
                });
                if !self.message.is_empty() { ui.add_space(5.0); ui.label(egui::RichText::new(&self.message).size(10.0).color(muted)); }
                if self.state.status == "waiting" {
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("Você está na posição {}", self.state.position.unwrap_or(0))).strong().color(egui::Color32::WHITE));
                        ui.label(egui::RichText::new(format!("{} na fila", self.state.queue_size.unwrap_or(0))).size(10.0).color(muted));
                        if ui.button("Sair da fila").clicked() { self.cancel(); }
                    });
                }
                if self.state.status == "ready" {
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
                    let seconds = self.state.expires_at.unwrap_or(now).saturating_sub(now) / 1000;
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("SUA VEZ · expira em {:02}:{:02}", seconds / 60, seconds % 60)).strong().color(accent));
                        if ui.add(egui::Button::new("CONECTAR / JOGAR").fill(accent).min_size(egui::vec2(170.0, 36.0))).clicked() {
                            if let Err(e) = open::that(format!("fivem://connect/{}", server_endpoint())) { self.message = format!("Não consegui abrir o FiveM: {e}"); }
                        }
                    });
                }
                if self.state.status == "expired" { ui.label(egui::RichText::new("Sua vaga expirou. Entre na fila novamente.").color(egui::Color32::from_rgb(239, 165, 118))); }
            });
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Launcher RP  ·  Atualizações").size(10.0).strong().color(muted));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(version) = self.update.as_ref().map(|u| u.version.clone()) {
                        if ui.add_enabled(!self.update_busy, egui::Button::new(format!("Atualizar para v{version}"))).clicked() {
                            self.install_update();
                        }
                    }
                    if ui.add_enabled(!self.update_busy, egui::Button::new("Verificar atualização")).clicked() { self.check_update(); }
                });
            });
            ui.label(egui::RichText::new(&self.update_message).size(9.0).color(muted));
            ui.label(egui::RichText::new(if self.device_id.is_some() {
                "Dispositivo reconhecido localmente · nenhum dado de hardware coletado ou enviado".to_owned()
            } else {
                "ID local indisponível · nenhum dado de hardware coletado ou enviado".to_owned()
            }).size(9.0).color(muted));
            if let Some(update) = &self.update {
                if !update.notes.is_empty() {
                    ui.label(egui::RichText::new(&update.notes).size(9.0).color(muted));
                }
            }
        });
    }
}

fn main() -> eframe::Result {
    if launch_staged_update() { return Ok(()); }
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([860.0, 620.0]).with_min_inner_size([760.0, 570.0]), ..Default::default() };
    eframe::run_native("Launcher RP", options, Box::new(|_cc| Ok(Box::<Launcher>::default())))
}
