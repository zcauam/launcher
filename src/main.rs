use eframe::egui;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn api_url() -> String { std::env::var("QUEUE_API_URL").unwrap_or_else(|_| "http://127.0.0.1:3000".into()) }
fn server_endpoint() -> String { std::env::var("FIVEM_SERVER").unwrap_or_else(|_| "127.0.0.1:30120".into()) }
fn manifest_url() -> String {
    std::env::var("NORTHSIDE_UPDATE_MANIFEST_URL").ok()
        .or_else(|| option_env!("NORTHSIDE_UPDATE_MANIFEST_URL").map(str::to_owned))
        .unwrap_or_default()
}

#[derive(Clone, Deserialize)]
struct UpdateManifest {
    version: String,
    installer_url: String,
    sha256: String,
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
    state: QueueState,
    message: String,
    next_poll: Instant,
    busy: bool,
    update: Option<UpdateManifest>,
    update_message: String,
    update_busy: bool,
}

impl Default for Launcher {
    fn default() -> Self {
        Self {
            license: String::new(),
            state: QueueState::default(),
            message: "Informe sua licença FiveM para entrar na fila.".into(),
            next_poll: Instant::now(),
            busy: false,
            update: None,
            update_message: "Atualizações serão publicadas pelo GitHub Releases.".into(),
            update_busy: false,
        }
    }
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

    fn join_queue(&mut self) {
        let license = self.license.trim().to_lowercase();
        if !valid_license(&license) {
            self.message = "A licença deve começar com license: e conter 32 caracteres hexadecimais.".into();
            return;
        }
        self.busy = true;
        let result = ureq::post(&format!("{}/api/queue", api_url()))
            .send_json(JoinRequest { license: &license })
            .map_err(|e| e.to_string())
            .and_then(|r| r.into_json::<QueueState>().map_err(|e| e.to_string()));
        self.busy = false;
        match result {
            Ok(state) => { self.state = state; self.license = license; self.message = "Entrada na fila confirmada.".into(); self.next_poll = Instant::now(); }
            Err(_) => self.message = "Não foi possível entrar. Verifique se o serviço da fila está ativo.".into(),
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
            self.update_message = "Defina NORTHSIDE_UPDATE_MANIFEST_URL na compilação do launcher.".into();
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
        self.update_message = "Baixando e verificando o instalador...".into();
        let result = (|| -> Result<PathBuf, String> {
            let response = ureq::get(&update.installer_url).call().map_err(|e| e.to_string())?;
            let mut bytes = Vec::new();
            response.into_reader().take(512 * 1024 * 1024).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            if bytes.is_empty() || bytes.len() as u64 >= 512 * 1024 * 1024 { return Err("O instalador está vazio ou excede 512 MB.".into()); }
            let digest = format!("{:x}", Sha256::digest(&bytes));
            if !digest.eq_ignore_ascii_case(&update.sha256) { return Err("O hash SHA-256 do instalador não confere. Download descartado.".into()); }
            let path = std::env::temp_dir().join(format!("NorthsideLauncher-Setup-{}.exe", update.version));
            std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
            Ok(path)
        })();
        self.update_busy = false;
        match result {
            Ok(path) => match open::that(&path) {
                Ok(()) => self.update_message = "Instalador aberto. Siga as etapas para concluir a atualização.".into(),
                Err(e) => self.update_message = format!("Download conferido em {} mas não consegui abrir: {e}", path.display()),
            },
            Err(e) => self.update_message = format!("Falha na atualização: {e}"),
        }
    }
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
        ui.ctx().request_repaint_after(Duration::from_millis(250));

        egui::CentralPanel::default().frame(egui::Frame::new().fill(egui::Color32::from_rgb(12, 15, 16)).inner_margin(egui::Margin::same(30))).show(ui, |ui| {
            ui.set_max_width(620.0);
            ui.horizontal(|ui| {
                ui.heading(egui::RichText::new("NORTHSIDE").size(19.0).strong().color(egui::Color32::from_rgb(185, 239, 201)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(egui::RichText::new("●  SISTEMA ONLINE").size(11.0).color(egui::Color32::from_rgb(185, 239, 201))); });
            });
            ui.add_space(46.0);
            ui.label(egui::RichText::new("PORTAL DE CONEXÃO").size(10.0).strong().color(egui::Color32::from_rgb(147, 166, 154)));
            ui.add_space(8.0);
            ui.heading(egui::RichText::new("Seu próximo capítulo\ncomeça aqui.").size(38.0).strong().color(egui::Color32::from_rgb(239, 243, 239)));
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Entre na fila e conecte-se quando chegar sua vez.").size(13.0).color(egui::Color32::from_rgb(152, 163, 158)));
            ui.add_space(30.0);

            egui::Frame::group(ui.style()).fill(egui::Color32::from_rgb(19, 24, 25)).stroke(egui::Stroke::new(1.0, egui::Color32::from_rgb(39, 48, 45))).inner_margin(egui::Margin::same(22)).show(ui, |ui| {
                ui.label(egui::RichText::new("FILA DE ENTRADA").size(10.0).strong().color(egui::Color32::from_rgb(147, 166, 154)));
                ui.heading("Prepare sua conexão");
                ui.add_space(16.0);
                ui.label(egui::RichText::new("SUA LICENÇA FIVEM").size(10.0).strong());
                ui.add(egui::TextEdit::singleline(&mut self.license).hint_text("license:00000000000000000000000000000000").desired_width(f32::INFINITY));
                ui.add_space(10.0);
                if ui.add_enabled(!self.busy, egui::Button::new("ENTRAR NA FILA").min_size(egui::vec2(ui.available_width(), 38.0))).clicked() { self.join_queue(); }
                ui.add_space(7.0);
                ui.label(egui::RichText::new(&self.message).size(11.0).color(egui::Color32::from_rgb(135, 148, 140)));

                if !self.state.status.is_empty() {
                    ui.add_space(17.0);
                    ui.separator();
                    ui.add_space(7.0);
                    match self.state.status.as_str() {
                        "ready" => {
                            ui.horizontal(|ui| {
                                ui.heading(egui::RichText::new("Sua vez chegou").color(egui::Color32::from_rgb(185, 239, 201)));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { ui.label(format!("POSIÇÃO  {}", self.state.position.unwrap_or(1))); });
                            });
                            if let Some(exp) = self.state.expires_at {
                                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
                                let seconds = exp.saturating_sub(now) / 1000;
                                ui.label(format!("Conecte-se agora. Sua vaga expira em {:02}:{:02}.", seconds / 60, seconds % 60));
                            }
                            ui.add_space(7.0);
                            if ui.add(egui::Button::new("ABRIR FIVE M").min_size(egui::vec2(ui.available_width(), 38.0))).clicked() {
                                if let Err(e) = open::that(format!("fivem://connect/{}", server_endpoint())) { self.message = format!("Não consegui abrir o FiveM: {e}"); }
                            }
                        }
                        "waiting" => {
                            ui.heading(format!("Você está na fila · posição {}", self.state.position.unwrap_or(0)));
                            ui.label(format!("{} pessoa(s) aguardando. Atualização automática.", self.state.queue_size.unwrap_or(0)));
                        }
                        "expired" => { ui.heading("Sua vaga expirou"); ui.label("Entre na fila novamente para receber uma nova vaga."); }
                        _ => {}
                    }
                    if self.state.status == "waiting" || self.state.status == "ready" {
                        ui.add_space(8.0);
                        if ui.button("Sair da fila").clicked() { self.cancel(); }
                    }
                }
            });
            ui.add_space(20.0);
            ui.label(egui::RichText::new("CONEXÃO VALIDADA PELO SERVIDOR FIVE M").size(9.0).color(egui::Color32::from_rgb(93, 107, 100)));
            ui.add_space(20.0);
            ui.separator();
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.heading(egui::RichText::new("Atualizações").size(16.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(version) = self.update.as_ref().map(|u| u.version.clone()) {
                        if ui.add_enabled(!self.update_busy, egui::Button::new(format!("Baixar v{version} e instalar"))).clicked() { self.install_update(); }
                    }
                    if ui.add_enabled(!self.update_busy, egui::Button::new("Verificar versão")).clicked() { self.check_update(); }
                });
            });
            ui.label(egui::RichText::new(&self.update_message).size(10.0).color(egui::Color32::from_rgb(135, 148, 140)));
            if let Some(update) = &self.update {
                if !update.notes.is_empty() { ui.label(egui::RichText::new(&update.notes).size(10.0).color(egui::Color32::from_rgb(135, 148, 140))); }
            }
        });
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([700.0, 650.0]).with_min_inner_size([520.0, 560.0]), ..Default::default() };
    eframe::run_native("Northside Launcher", options, Box::new(|_cc| Ok(Box::<Launcher>::default())))
}
