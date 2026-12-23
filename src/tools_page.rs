#[cfg(windows)]
use crate::thx;
use crate::{
    audio,
    catalog::Driver,
    device_photos,
    devices::{self, Device, Result, UsbId},
    display, firmware, game, profiles,
    theme::{
        self, ACCENT, BORDER, BORDER_STRONG, ERROR, ERROR_BG, INSET, MUTED, OK, OK_BG, TEXT,
        TEXT_SECONDARY,
    },
    vxe_screen,
    worker::{Event, Request},
};
use eframe::egui::{self, Align, Align2, Color32, FontId, Frame, Layout, Margin, RichText, Stroke, StrokeKind, Ui};
#[cfg(windows)]
use std::{ffi::OsString, os::windows::ffi::OsStringExt};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::Sender,
};
#[cfg(windows)]
use windows::{
    Win32::UI::{
        Controls::Dialogs::{
            GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
            OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
        },
        Input::KeyboardAndMouse::GetActiveWindow,
    },
    core::{PCWSTR, PWSTR, w},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Firmware,
    Display,
    Audio,
    Games,
    Backups,
    Diagnostics,
}

impl Page {
    pub const ALL: [Self; 6] = [
        Self::Firmware,
        Self::Display,
        Self::Audio,
        Self::Games,
        Self::Backups,
        Self::Diagnostics,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Firmware => "固件",
            Self::Display => "显示屏",
            Self::Audio => "音频",
            Self::Games => "游戏配置",
            Self::Backups => "备份",
            Self::Diagnostics => "诊断",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            Self::Firmware => "验证固件包并更新有线 BitMouse 鼠标的固件",
            Self::Display => "为 ATK 和 VXE 屏幕上传图片并同步时钟",
            Self::Audio => "系统音量、N9 V2 耳机设置、均衡器及 THX",
            Self::Games => "游戏启动或获得焦点时自动切换配置",
            Self::Backups => "导出、验证和恢复配置，并通过同步文件夹进行同步",
            Self::Diagnostics => "查看 HID 事件日志和导出诊断报告",
        }
    }

    pub fn icon(self) -> theme::Icon {
        match self {
            Self::Firmware => theme::Icon::Firmware,
            Self::Display => theme::Icon::Display,
            Self::Audio => theme::Icon::Audio,
            Self::Games => theme::Icon::Games,
            Self::Backups => theme::Icon::Backups,
            Self::Diagnostics => theme::Icon::Diagnostics,
        }
    }
}

#[derive(Default)]
pub struct Tools {
    pub page: Option<Page>,
    busy: bool,
    notice: Option<Result<()>>,
    firmware_path: String,
    image_path: String,
    vxe_images: [String; 3],
    vxe_confirmed: bool,
    vxe_complete: bool,
    firmware: Option<firmware::Package>,
    firmware_confirmed: bool,
    hardware_writing: bool,
    firmware_message: Option<String>,
    display_device: u16,
    screen_slot: bool,
    screen_data: Vec<u8>,
    texture: Option<egui::TextureHandle>,
    progress: u8,
    mixer: Option<audio::Mixer>,
    mixer_draft: [Option<audio::Level>; 2],
    headset_product: Option<u16>,
    headset: Option<audio::Headset>,
    #[cfg(windows)]
    thx_status: Option<(u16, thx::Status)>,
    band_index: usize,
    bands: Option<[audio::Band; 10]>,
    band_draft: Option<audio::Band>,
    game_path: String,
    game_product: Option<UsbId>,
    game_profile: u8,
    games: Vec<game::Binding>,
    game_result: Option<Result<String>>,
    games_error: Option<String>,
    backup_path: String,
    backup: Option<Box<profiles::Backup>>,
    backup_message: Option<String>,
    sync_folder: String,
    cloud_initialized: bool,
    log_exported: Option<PathBuf>,
}

impl Tools {
    pub fn select_headset(&mut self, product: u16) {
        if !self.busy && self.headset_product != Some(product) {
            self.headset_product = Some(product);
            self.headset = None;
            self.bands = None;
        }
    }

    pub fn open(&mut self, page: Page, requests: &Sender<Request>) {
        if self.page != Some(page) && !self.busy {
            self.notice = None;
        }
        self.page = Some(page);
        if page == Page::Backups && !self.cloud_initialized {
            self.cloud_initialized = true;
            if let Some(path) = std::env::var_os("OneDrive").filter(|path| Path::new(path).is_dir())
            {
                self.sync_folder = path.to_string_lossy().into_owned();
            }
        }
        if page == Page::Audio && self.mixer.is_none() && !self.busy {
            self.send(Request::Mixer(None), requests);
        }
    }

    fn send(&mut self, request: Request, requests: &Sender<Request>) {
        self.notice = None;
        let hardware_writing = matches!(
            request,
            Request::Flash(..) | Request::VxeScreen(_, vxe_screen::Command::Static(_))
        );
        self.busy = requests.send(request).is_ok();
        self.hardware_writing = hardware_writing && self.busy;
        if !self.busy {
            self.notice = Some(Err("后台服务不可用".into()));
        }
    }

    pub fn event(&mut self, event: Event) {
        let completed_save = matches!(&event, Event::GamesSaved(_));
        match event {
            Event::DisplayProgress(value) => {
                self.progress = value;
                return;
            }
            Event::BackupProgress(value) => {
                self.progress = value;
                return;
            }
            Event::FirmwareProgress(value) => {
                self.progress = value;
                return;
            }
            Event::Backup(result) => {
                self.notice = Some(result.map(|value| match value {
                    profiles::Response::Exported(path) => {
                        self.backup_message = Some(format!("副本已保存至 {}", path.display()));
                    }
                    profiles::Response::Inspected(backup) => self.backup = Some(backup),
                    profiles::Response::Restored(count) => {
                        self.backup_message = Some(if count == 0 {
                            "设置已一致".into()
                        } else {
                            format!("已恢复 {count} 项设置")
                        });
                    }
                }))
            }
            Event::Firmware(result) => {
                self.notice = Some(result.map(|value| self.firmware = Some(value)))
            }
            Event::Flashed(result) => {
                self.notice = Some(result.map(|message| self.firmware_message = Some(message)));
            }
            #[cfg(windows)]
            Event::Thx(product, result) => {
                self.thx_status = None;
                self.notice = Some(result.map(|status| self.thx_status = Some((product, status))));
            }
            Event::LogExported(result) => {
                self.notice = Some(result.map(|path| self.log_exported = Some(path)));
            }
            Event::Display(result) => {
                self.notice = Some(result.map(|data| {
                    self.screen_data = data;
                    self.texture = None;
                }))
            }
            Event::VxeScreen(result) => {
                self.vxe_complete = result.is_ok();
                self.notice = Some(result);
            }
            Event::Mixer(value) => {
                self.mixer_draft = value.each_ref().map(|level| level.as_ref().ok().copied());
                self.mixer = Some(value);
            }
            Event::Audio(result) => {
                self.notice = Some(result.map(|value| match value {
                    audio::Response::Status(value) => self.headset = Some(value),
                    audio::Response::Bands(bands) => {
                        self.band_draft = Some(bands[self.band_index]);
                        self.bands = Some(bands);
                    }
                    audio::Response::Band(index, band) => {
                        self.band_draft = Some(band);
                        if let Some(bands) = &mut self.bands {
                            bands[usize::from(index)] = band;
                        }
                    }
                }))
            }
            Event::Games(result) | Event::GamesSaved(result) => {
                if completed_save {
                    self.busy = false;
                }
                match result {
                    Ok(bindings) => {
                        self.games = bindings;
                        self.games_error = None;
                    }
                    Err(error) => self.games_error = Some(error),
                }
                // The initial load can arrive before any UI request.
                return;
            }
            _ => unreachable!(),
        }
        self.busy = false;
        self.hardware_writing = false;
    }

    pub fn game_result(&mut self, name: String, result: &Result<game::Activation>, manual: bool) {
        if manual {
            self.busy = false;
        }
        self.game_result = Some(match result {
            Ok(activation) => {
                if activation.changed && self.headset_product == Some(activation.device.product) {
                    self.headset = None;
                    self.bands = None;
                }
                Ok(format!(
                    "{name} 的配置已在 {} 上启用",
                    activation.device.name
                ))
            }
            Err(error) => Err(format!("{name} · {error}")),
        });
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        page: Page,
        devices: &[Device],
        selected: Option<&Device>,
        requests: &Sender<Request>,
        photos: &mut device_photos::Library,
    ) {
        ui.horizontal(|ui| {
            ui.label(theme::heading(page.title(), 24.0));
            if self.busy {
                ui.spinner();
            }
        });
        ui.label(
            RichText::new(page.subtitle())
                .size(13.5)
                .color(TEXT_SECONDARY),
        );
        if let Some(Err(error)) = &self.notice {
            theme::notice_banner(ui, true, error);
        }
        if self.busy && (self.hardware_writing || matches!(page, Page::Display | Page::Backups)) {
            ui.add(
                egui::ProgressBar::new(f32::from(self.progress) / 100.0)
                    .fill(ACCENT)
                    .show_percentage(),
            );
        }
        let request = ui
            .add_enabled_ui(!self.busy, |ui| match page {
                Page::Firmware => self.firmware(ui, selected),
                Page::Display => self.display(ui, devices),
                Page::Audio => self.audio(ui, devices, photos),
                Page::Games => self.games(ui, devices),
                Page::Backups => self.backups(ui, selected),
                Page::Diagnostics => self.diagnostics(ui),
            })
            .inner;
        if let Some(request) = request {
            self.send(request, requests);
        }
    }

    pub fn hardware_writing(&self) -> bool {
        self.hardware_writing
    }

    fn diagnostics(&mut self, ui: &mut Ui) -> Option<Request> {
        card(ui, |ui| {
            ui.label(theme::heading(
                format!("ATK Hub Rust {}", crate::VERSION),
                19.0,
            ));
            ui.add_space(4.0);
            match crate::diagnostics::path() {
                Ok(path) => {
                    theme::setting_row(ui, "日志文件", None, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(path.display().to_string())
                                    .size(13.0)
                                    .monospace()
                                    .color(TEXT_SECONDARY),
                            )
                            .wrap(),
                        );
                    });
                }
                Err(error) => theme::notice_banner(ui, true, &error),
            };
            if let Some(path) = &self.log_exported {
                ui.add_space(4.0);
                theme::notice_banner(
                    ui,
                    false,
                    &format!("日志已保存至 {}", path.display()),
                );
            }
            theme::divider(ui);
            if theme::action(
                ui,
                "导出日志",
                Some(theme::Icon::Diagnostics),
                true,
                true,
            )
            .clicked()
                && let Some(path) = file_dialog("导出日志", Some(("日志", "log")))
            {
                self.log_exported = None;
                return Some(Request::ExportLog(path));
            }
            None
        })
    }

    fn backups(&mut self, ui: &mut Ui, selected: Option<&Device>) -> Option<Request> {
        let request = card(ui, |ui| {
            ui.label(theme::heading("设备设置", 19.0));
            ui.add_space(4.0);
            let device = selected.filter(|device| profiles::supported(device));
            if let Some(device) = device {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(&device.name).family(theme::semibold()));
                    theme::badge(
                        ui,
                        &format!("USB {}", device.usb_id()),
                        TEXT_SECONDARY,
                        INSET,
                        Some(BORDER),
                    );
                });
            } else {
                ui.label(
                    RichText::new(
                        "请先在侧边栏选择兼容的设备，再返回此处。",
                    )
                    .color(TEXT_SECONDARY),
                );
            }
            if let Some(message) = &self.backup_message {
                ui.add_space(4.0);
                theme::notice_banner(ui, false, message);
            }
            ui.add_space(6.0);
            if theme::action(
                ui,
                "导出设置",
                Some(theme::Icon::Backups),
                false,
                device.is_some(),
            )
            .clicked()
                && let (Some(device), Some(path)) = (device, save_profile_file())
            {
                self.backup_message = None;
                self.progress = 0;
                return Some(Request::Backup(profiles::Command::Export(
                    device.clone(),
                    path,
                )));
            }
            theme::divider(ui);
            let old_path = self.backup_path.clone();
            file_field(
                ui,
                &mut self.backup_path,
                "适用于 HFD 键盘的 .json 或 .bin 配置",
            );
            if old_path != self.backup_path {
                self.backup = None;
            }
            ui.add_space(4.0);
            if theme::action(
                ui,
                "验证文件",
                None,
                false,
                !self.backup_path.trim().is_empty(),
            )
            .clicked()
            {
                self.backup = None;
                self.backup_message = None;
                self.progress = 0;
                return Some(Request::Backup(profiles::Command::Inspect(
                    file_path(&self.backup_path),
                    device.cloned(),
                )));
            }
            if let Some(backup) = &self.backup {
                theme::divider(ui);
                ui.label(theme::heading(&backup.name, 17.0));
                ui.label(RichText::new(backup.summary()).color(TEXT_SECONDARY));
                if backup.original {
                    ui.label(
                        RichText::new("可从 .bin 导入 HFD 设置、灯光、常规按键功能和兼容的板载宏。复杂组合键需使用官方 ATK Hub。")
                            .size(12.5)
                            .color(MUTED),
                    );
                }
                let target = device.filter(|device| backup.matches(device));
                if device.is_some() && target.is_none() {
                    ui.add_space(4.0);
                    theme::notice_banner(
                        ui,
                        true,
                        "配置属于其他型号或协议。",
                    );
                }
                ui.add_space(4.0);
                if theme::action(
                    ui,
                    "恢复到设备",
                    Some(theme::Icon::Check),
                    true,
                    target.is_some(),
                )
                .clicked()
                    && let Some(device) = target
                {
                    self.backup_message = None;
                    self.progress = 0;
                    return Some(Request::Backup(profiles::Command::Restore(
                        device.clone(),
                        backup.clone(),
                    )));
                }
            }
            None
        });
        request.or_else(|| self.cloud(ui, selected))
    }

    fn cloud(&mut self, ui: &mut Ui, selected: Option<&Device>) -> Option<Request> {
        card(ui, |ui| {
            ui.label(theme::heading("云同步文件夹", 19.0));
            ui.label(
                RichText::new("请选择由 OneDrive 等云客户端同步的文件夹。每次导出都会创建独立副本。")
                    .size(13.0)
                    .color(TEXT_SECONDARY),
            );
            ui.add_space(4.0);
            ui.add_sized(
                [ui.available_width(), 30.0],
                egui::TextEdit::singleline(&mut self.sync_folder)
                    .hint_text("云同步文件夹路径"),
            );
            let selected = selected.filter(|device| profiles::supported(device));
            let available = selected.is_some() && !self.sync_folder.trim().is_empty();
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let publish =
                    theme::action(ui, "保存副本", Some(theme::Icon::Check), true, available)
                        .clicked();
                let inspect =
                    theme::action(ui, "打开最新副本", None, false, available).clicked();
                if !publish && !inspect {
                    return None;
                }
                let device = selected?.clone();
                let folder = file_path(&self.sync_folder);
                self.backup = None;
                self.backup_message = None;
                self.progress = 0;
                Some(Request::Backup(if publish {
                    profiles::Command::Publish(device, folder)
                } else {
                    profiles::Command::SyncInspect(device, folder)
                }))
            })
            .inner
        })
    }

    fn firmware(&mut self, ui: &mut Ui, selected: Option<&Device>) -> Option<Request> {
        card(ui, |ui| {
            ui.label(theme::heading("固件更新", 19.0));
            ui.label(
                RichText::new("支持将兼容的 FWATKPAK 固件写入有线 BitMouse 鼠标。其他格式请使用 ATK 官方更新中心。")
                    .size(13.0)
                    .color(TEXT_SECONDARY),
            );
            ui.hyperlink_to(
                "打开官方更新中心",
                firmware::OFFICIAL_URL,
            );
            ui.add_space(6.0);
            let previous = self.firmware_path.clone();
            file_field(ui, &mut self.firmware_path, "固件文件路径");
            if previous != self.firmware_path {
                self.firmware = None;
                self.firmware_confirmed = false;
                self.firmware_message = None;
            }
            ui.add_space(4.0);
            let request = theme::action(
                ui,
                "验证文件",
                Some(theme::Icon::Firmware),
                true,
                !self.firmware_path.trim().is_empty(),
            )
            .clicked()
            .then(|| {
                self.firmware = None;
                Request::Firmware(file_path(&self.firmware_path))
            });
            if let Some(package) = &self.firmware {
                theme::divider(ui);
                if !package.name.is_empty() {
                    ui.label(theme::heading(&package.name, 17.0));
                }
                theme::inset_panel().show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    theme::setting_row(ui, "固件镜像", None, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "版本 0x{:04X} · {} 字节 · {} 个分区",
                                package.version, package.size, package.sections
                            ))
                            .monospace()
                            .size(13.0),
                        );
                    });
                    theme::setting_row(ui, "USB 标识", None, |ui| {
                        ui.label(
                            RichText::new(format!(
                                "设备 {:04X}:{:04X} · 引导程序 {:04X}:{:04X}",
                                package.normal.0, package.normal.1, package.boot.0, package.boot.1
                            ))
                            .monospace()
                            .size(13.0),
                        );
                    });
                    if let Some((cid, mid)) = package.model_id {
                        theme::setting_row(ui, "传感器型号", None, |ui| {
                            ui.label(
                                RichText::new(format!("CID {cid} · MID {mid}"))
                                    .monospace()
                                    .size(13.0),
                            );
                        });
                    }
                    theme::setting_row(ui, "校验和", None, |ui| {
                        ui.label(
                            RichText::new(if package.integrity {
                                "校验和匹配"
                            } else {
                                "已读取 COMPX 标头。请在 ATK 更新中心验证内容的完整性。"
                            })
                            .size(13.0)
                            .color(if package.integrity { OK } else { TEXT_SECONDARY }),
                        );
                    });
                });
                if let Some(device) = selected {
                    ui.add_space(6.0);
                    if package.matches(device) {
                        theme::badge(
                            ui,
                            "所选设备的 USB 标识匹配",
                            OK,
                            OK_BG,
                            Some(Color32::from_rgb(35, 78, 56)),
                        );
                    } else {
                        theme::badge(
                            ui,
                            "所选设备的 USB 标识不匹配",
                            ERROR,
                            ERROR_BG,
                            Some(Color32::from_rgb(92, 40, 44)),
                        );
                    }
                    if let Some(fingerprint) = package.writable
                        && package.matches(device)
                        && crate::firmware_bitmouse::supported(device)
                    {
                        ui.add_space(6.0);
                        theme::toggle(
                            ui,
                            &mut self.firmware_confirmed,
                            &format!(
                                "此固件适用于 {}。鼠标已通过 USB 线连接。",
                                device.name
                            ),
                        );
                        ui.add_space(6.0);
                        if theme::action(
                            ui,
                            "写入固件",
                            Some(theme::Icon::Check),
                            true,
                            self.firmware_confirmed,
                        )
                        .clicked()
                        {
                            self.firmware_confirmed = false;
                            self.firmware_message = None;
                            self.progress = 0;
                            return Some(Request::Flash(
                                device.clone(),
                                file_path(&self.firmware_path),
                                fingerprint,
                            ));
                        }
                    }
                }
            }
            if let Some(message) = &self.firmware_message {
                ui.add_space(6.0);
                theme::notice_banner(ui, false, message);
            }
            request
        })
    }

    fn display(&mut self, ui: &mut Ui, devices: &[Device]) -> Option<Request> {
        let dock = card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::heading("底座屏幕图像", 19.0));
                theme::badge(
                    ui,
                    "320 × 172 · PNG, JPEG, BMP",
                    TEXT_SECONDARY,
                    INSET,
                    Some(BORDER),
                );
            });
            ui.label(
                RichText::new("ATK Wireless Charging-S")
                    .size(13.0)
                    .color(TEXT_SECONDARY),
            );
            self.display_device = devices
                .iter()
                .find(|device| device.has_display())
                .map_or(0, |device| device.product);
            let connected = self.display_device == devices::DISPLAY_PRODUCT;
            if !connected {
                ui.label(
                    RichText::new("连接底座后即可读取或写入图像。")
                        .size(13.0)
                        .color(MUTED),
                );
            }
            ui.add_space(4.0);
            file_field(ui, &mut self.image_path, "图像文件路径");
            let slot = |sleep| {
                if sleep {
                    display::Slot::Sleep
                } else {
                    display::Slot::Boot
                }
            };
            let mut request = None;
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                if theme::action_compact(
                    ui,
                    "预览",
                    None,
                    false,
                    !self.image_path.trim().is_empty(),
                )
                .clicked()
                {
                    self.screen_data.clear();
                    self.texture = None;
                    request = Some(Request::Display(
                        self.display_device,
                        display::Command::Preview(file_path(&self.image_path)),
                    ));
                }
                Frame::new()
                    .fill(INSET)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(6)
                    .inner_margin(Margin::same(3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            if theme::segmented_button(ui, !self.screen_slot, "启动").clicked() {
                                self.screen_slot = false;
                            }
                            if theme::segmented_button(ui, self.screen_slot, "休眠").clicked() {
                                self.screen_slot = true;
                            }
                        });
                    });
                let target = slot(self.screen_slot);
                if theme::action_compact(
                    ui,
                    "从显示屏读取",
                    Some(theme::Icon::Reload),
                    false,
                    connected,
                )
                .clicked()
                {
                    request = Some(Request::Display(
                        self.display_device,
                        display::Command::Read(target),
                    ));
                }
                if theme::action_compact(
                    ui,
                    "写入所选槽位",
                    Some(theme::Icon::Check),
                    true,
                    connected && !self.screen_data.is_empty(),
                )
                .clicked()
                {
                    request = Some(Request::Display(
                        self.display_device,
                        display::Command::Write(target, self.screen_data.clone()),
                    ));
                }
            });
            if !self.screen_data.is_empty() {
                ui.add_space(6.0);
                let texture = self.texture.get_or_insert_with(|| {
                    ui.ctx().load_texture(
                        "dock-preview",
                        egui::ColorImage::from_rgb(
                            [display::WIDTH, display::HEIGHT],
                            &display::pixels(&self.screen_data),
                        ),
                        egui::TextureOptions::LINEAR,
                    )
                });
                Frame::new()
                    .fill(Color32::from_rgb(10, 11, 13))
                    .stroke(Stroke::new(1.0_f32, BORDER_STRONG))
                    .corner_radius(8)
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.image((
                            texture.id(),
                            egui::vec2(display::WIDTH as f32, display::HEIGHT as f32),
                        ));
                    });
            }
            if request.is_some() {
                self.progress = 0;
            } else if self.progress == 100 && self.notice.as_ref().is_some_and(Result::is_ok) {
                ui.add_space(4.0);
                theme::notice_banner(ui, false, "传输完成");
            }
            request
        });
        let vxe = self.vxe_display(ui, devices);
        dock.or(vxe)
    }

    fn vxe_display(&mut self, ui: &mut Ui, devices: &[Device]) -> Option<Request> {
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::heading("VXE V75 PRO 屏幕", 19.0));
                theme::badge(
                    ui,
                    "320 × 172 · PNG, JPEG, BMP",
                    TEXT_SECONDARY,
                    INSET,
                    Some(BORDER),
                );
            });
            let mut choices = devices
                .iter()
                .filter(|device| vxe_screen::supported(device));
            let device = choices.next().filter(|_| choices.next().is_none());
            if device.is_none() {
                ui.label(
                    RichText::new("请通过 USB 线连接一把 VXE V75 PRO 键盘。")
                        .size(13.0)
                        .color(TEXT_SECONDARY),
                );
            }
            ui.add_space(4.0);
            if theme::action_compact(ui, "同步时钟", None, false, device.is_some())
                .clicked()
            {
                self.vxe_complete = false;
                self.progress = 0;
                return Some(Request::VxeScreen(
                    device?.clone(),
                    vxe_screen::Command::Clock,
                ));
            }
            theme::divider(ui);
            ui.label(RichText::new("屏幕壁纸（3 个槽位）").color(TEXT_SECONDARY));
            for (index, image) in self.vxe_images.iter_mut().enumerate() {
                ui.push_id(index, |ui| {
                    file_field(ui, image, &format!("壁纸 {}", index + 1))
                });
            }
            ui.add_space(4.0);
            theme::toggle(
                ui,
                &mut self.vxe_confirmed,
                "替换键盘屏幕中的所有壁纸",
            );
            ui.add_space(4.0);
            if theme::action(
                ui,
                "写入三张壁纸",
                Some(theme::Icon::Check),
                true,
                device.is_some()
                    && self.vxe_confirmed
                    && self.vxe_images.iter().all(|image| !image.trim().is_empty()),
            )
            .clicked()
            {
                self.vxe_confirmed = false;
                self.vxe_complete = false;
                self.progress = 0;
                let paths = Box::new(self.vxe_images.each_ref().map(|path| file_path(path)));
                return Some(Request::VxeScreen(
                    device?.clone(),
                    vxe_screen::Command::Static(paths),
                ));
            }
            if self.vxe_complete {
                ui.add_space(4.0);
                theme::notice_banner(ui, false, "显示屏已确认传输");
            }
            None
        })
    }

    fn audio(
        &mut self,
        ui: &mut Ui,
        devices: &[Device],
        photos: &mut device_photos::Library,
    ) -> Option<Request> {
        let mut request = card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::heading("系统声音", 19.0));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    theme::action_compact(ui, "刷新", Some(theme::Icon::Reload), false, true)
                        .clicked()
                })
                .inner
            })
            .inner
            .then_some(Request::Mixer(None))
            .or_else(|| {
                let saved = self.mixer.as_ref()?;
                let mut change = None;
                for (index, (title, endpoint)) in [
                    ("默认扬声器", audio::Endpoint::Output),
                    ("默认麦克风", audio::Endpoint::Input),
                ]
                .into_iter()
                .enumerate()
                {
                    match (&saved[index], &mut self.mixer_draft[index]) {
                        (Ok(previous), Some(draft)) => {
                            theme::setting_row(ui, title, None, |ui| {
                                ui.add(
                                    egui::Slider::new(&mut draft.volume, 0.0..=1.0)
                                        .custom_formatter(|value, _| {
                                            format!("{:.0}%", value * 100.0)
                                        }),
                                );
                                theme::toggle(ui, &mut draft.muted, "静音");
                                if theme::action_compact(
                                    ui,
                                    "应用",
                                    Some(theme::Icon::Check),
                                    true,
                                    draft != previous,
                                )
                                .clicked()
                                {
                                    change =
                                        Some(Request::Mixer(Some((endpoint, *previous, *draft))));
                                }
                            });
                        }
                        (Err(error), _) => {
                            ui.label(
                                RichText::new(format!("{title} · {error}"))
                                    .size(13.0)
                                    .color(TEXT_SECONDARY),
                            );
                        }
                        _ => {}
                    }
                }
                change
            })
        });
        let headset = card(ui, |ui| self.headset(ui, devices, photos));
        if headset.is_some() {
            request = headset;
        }
        #[cfg(windows)]
        if let Some(product) = self
            .headset_product
            .filter(|&product| thx::supported(product))
        {
            let thx = self.thx(ui, product);
            return request.or(thx);
        }
        request
    }

    #[cfg(windows)]
    fn thx(&mut self, ui: &mut Ui, product: u16) -> Option<Request> {
        card(ui, |ui| {
            ui.label(theme::heading("THX Spatial Audio", 19.0));
            ui.label(
                RichText::new("使用已安装的 N9 V2 Ultimate THX 驱动。")
                    .size(13.0)
                    .color(TEXT_SECONDARY),
            );
            ui.add_space(4.0);
            if theme::action_compact(
                ui,
                "读取 THX 设置",
                Some(theme::Icon::Reload),
                false,
                true,
            )
            .clicked()
            {
                return Some(Request::Thx(product, thx::Command::Read));
            }
            let status = self
                .thx_status
                .as_ref()
                .filter(|(loaded, _)| *loaded == product)
                .map(|(_, status)| status)?;
            if !status.active {
                ui.label(
                    RichText::new("THX 服务中的耳机输出未启用。")
                        .color(TEXT_SECONDARY),
                );
                return None;
            }
            theme::divider(ui);
            let mut enabled = status.render;
            if theme::toggle(ui, &mut enabled, "THX 处理").changed() {
                return Some(Request::Thx(product, thx::Command::Render(enabled)));
            }
            let mut spatial = status.spatial;
            if theme::toggle(ui, &mut spatial, "空间音频").changed() {
                return Some(Request::Thx(product, thx::Command::Spatial(spatial)));
            }
            let mut selected = status.selected.as_str();
            theme::setting_row(ui, "THX 预设", None, |ui| {
                egui::ComboBox::from_id_salt("thx-preset")
                    .width(200.0)
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for preset in &status.presets {
                            ui.selectable_value(&mut selected, preset.as_str(), preset);
                        }
                    });
            });
            (selected != status.selected)
                .then(|| Request::Thx(product, thx::Command::Preset(selected.into())))
        })
    }

    fn headset(
        &mut self,
        ui: &mut Ui,
        devices: &[Device],
        photos: &mut device_photos::Library,
    ) -> Option<Request> {
        ui.label(theme::heading("ATK N9 V2 耳机", 19.0));
        let choices: Vec<_> = devices
            .iter()
            .filter(|device| device.driver == Some(Driver::Bolutek))
            .collect();
        if !choices
            .iter()
            .any(|device| self.headset_product == Some(device.product))
        {
            self.headset_product = choices.first().map(|device| device.product);
            self.headset = None;
            self.bands = None;
        }
        if choices.is_empty() {
            ui.label(
                RichText::new(
                    "连接 Ultimate、Pro 或 Ultra 后即可配置耳机。",
                )
                .size(13.0)
                .color(TEXT_SECONDARY),
            );
            return None;
        }
        let previous = self.headset_product;
        device_picker(ui, "headset", &choices, &mut self.headset_product);
        let product = self.headset_product?;
        if let Some(device) = choices.iter().find(|device| device.product == product)
            && let Some(photo) = photos.device(ui.ctx(), device, None)
        {
            ui.add_space(4.0);
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), 146.0),
                egui::Sense::hover(),
            );
            ui.painter().rect(
                rect,
                6,
                INSET,
                Stroke::new(1.0_f32, BORDER),
                StrokeKind::Inside,
            );
            theme::dot_grid(ui.painter(), rect, 16.0, BORDER.gamma_multiply(0.55));
            crate::illustration::photo(ui.painter(), rect.shrink(10.0), &photo);
        }
        if previous != Some(product) {
            self.headset = None;
            self.bands = None;
        }
        ui.add_space(6.0);
        let read = theme::action_compact(
            ui,
            "读取设置",
            Some(theme::Icon::Reload),
            false,
            true,
        )
        .clicked();
        if read || previous != Some(product) {
            return Some(Request::Audio(product, audio::Command::Read));
        }
        let status = self.headset.clone()?;
        let version = status.firmware.map(|value| value.to_string()).join(".");
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            match status.battery {
                Some(value) => {
                    let label = format!(
                        "电量 {value}%{}",
                        if status.charging {
                            " · 正在充电"
                        } else {
                            ""
                        }
                    );
                    theme::badge(
                        ui,
                        &label,
                        OK,
                        OK_BG,
                        Some(Color32::from_rgb(35, 78, 56)),
                    );
                }
                None => {
                    theme::badge(ui, "耳机离线", TEXT_SECONDARY, INSET, Some(BORDER));
                }
            }
            theme::badge(
                ui,
                &format!("固件 {version}"),
                TEXT_SECONDARY,
                INSET,
                Some(BORDER),
            );
            theme::badge(
                ui,
                if status.surround {
                    "7.1 模式已开启"
                } else {
                    "7.1 模式已关闭"
                },
                if status.surround { OK } else { MUTED },
                if status.surround { OK_BG } else { INSET },
                Some(BORDER),
            );
        });
        theme::divider(ui);
        let mut command = None;
        ui.add_enabled_ui(status.battery.is_some(), |ui| {
            if let Some(value) = options(
                ui,
                "headset-eq",
                "均衡器",
                status.eq,
                &[
                    (0, game::AUDIO_PROFILES[0]),
                    (1, game::AUDIO_PROFILES[1]),
                    (2, game::AUDIO_PROFILES[2]),
                ],
            ) {
                command = Some(audio::Command::Eq(value));
            }
            if let Some(value) = options(
                ui,
                "headset-timer",
                "关机计时",
                status.timer,
                &[
                    (1, "10 分钟"),
                    (2, "20 分钟"),
                    (4, "30 分钟"),
                    (9, "60 分钟"),
                    (255, "关闭计时"),
                ],
            ) {
                command = Some(audio::Command::Timer(value));
            }
            let mut spatial = status.spatial;
            if theme::toggle(ui, &mut spatial, "耳机空间音频").changed() {
                command = Some(audio::Command::Spatial(spatial));
            }
            let mut enabled = status.sidetone;
            if theme::toggle(ui, &mut enabled, "麦克风监听").changed() {
                command = Some(audio::Command::Sidetone(
                    enabled,
                    if enabled {
                        status.sidetone_volume.clamp(1, 4)
                    } else {
                        0
                    },
                ));
            }
            if status.sidetone
                && let Some(value) = options(
                    ui,
                    "sidetone",
                    "监听音量",
                    status.sidetone_volume,
                    &[
                        (1, "1 档"),
                        (2, "2 档"),
                        (3, "3 档"),
                        (4, "4 档"),
                    ],
                )
            {
                command = Some(audio::Command::Sidetone(true, value));
            }
            match &status.prompt {
                Ok(saved) => {
                    let levels: Vec<_> = (0..=15).map(|value| (value, value.to_string())).collect();
                    let levels: Vec<_> = levels
                        .iter()
                        .map(|(value, title)| (*value, title.as_str()))
                        .collect();
                    if let Some(value) =
                        options(ui, "headset-prompt", "提示音音量", *saved, &levels)
                    {
                        command = Some(audio::Command::Prompt(value));
                    }
                }
                Err(error) => {
                    ui.label(RichText::new(error).size(13.0).color(MUTED));
                }
            }
            theme::divider(ui);
            if theme::action_compact(
                ui,
                "读取 10 段均衡器",
                Some(theme::Icon::Reload),
                false,
                true,
            )
            .clicked()
            {
                command = Some(audio::Command::ReadBands);
            }
            if let Some(band) = self.band_editor(ui) {
                command = Some(band);
            }
        });
        command.map(|value| Request::Audio(product, value))
    }

    fn band_editor(&mut self, ui: &mut Ui) -> Option<audio::Command> {
        let bands = self.bands?;
        ui.add_space(6.0);
        let width = ui.available_width().max(260.0);
        let (chart_rect, _) = ui.allocate_exact_size(egui::vec2(width, 118.0), egui::Sense::hover());
        if ui.is_rect_visible(chart_rect) {
            let painter = ui.painter();
            painter.rect(
                chart_rect,
                6,
                INSET,
                Stroke::new(1.0_f32, BORDER),
                StrokeKind::Inside,
            );
            let plot = chart_rect.shrink2(egui::vec2(12.0, 14.0));
            let plot_bottom = plot.bottom() - 14.0;
            let plot_height = (plot_bottom - plot.top()).max(24.0);
            let mid_y = plot.top() + plot_height * 0.5;
            for y in [plot.top(), mid_y, plot_bottom] {
                painter.line_segment(
                    [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
                    Stroke::new(1.0_f32, BORDER),
                );
            }
            let col_w = plot.width() / 10.0;
            for (index, band) in bands.iter().enumerate() {
                let col_rect = egui::Rect::from_min_max(
                    egui::pos2(plot.left() + index as f32 * col_w, chart_rect.top() + 4.0),
                    egui::pos2(plot.left() + (index + 1) as f32 * col_w, chart_rect.bottom() - 4.0),
                );
                let resp = ui.interact(
                    col_rect,
                    ui.make_persistent_id(("eq-bar", index)),
                    egui::Sense::click(),
                );
                let selected = index == self.band_index;
                if selected {
                    painter.rect(
                        col_rect.shrink(2.0),
                        4,
                        theme::ACCENT_SUBTLE.gamma_multiply(0.55),
                        Stroke::new(1.0_f32, theme::ACCENT_BORDER),
                        StrokeKind::Inside,
                    );
                } else if resp.hovered() {
                    painter.rect_filled(col_rect.shrink(2.0), 4, theme::CONTROL);
                }
                if resp.clicked() && index != self.band_index {
                    self.band_index = index;
                    self.band_draft = Some(bands[index]);
                }

                let norm = (f32::from(band.gain) / 200.0).clamp(-1.0, 1.0);
                let bar_y = mid_y - norm * (plot_height * 0.48);
                let bar_w = (col_w * 0.42).clamp(8.0, 18.0);
                let (top_y, bot_y) = if bar_y <= mid_y {
                    (bar_y.min(mid_y - 2.0), mid_y)
                } else {
                    (mid_y, bar_y.max(mid_y + 2.0))
                };
                let bar_rect = egui::Rect::from_min_max(
                    egui::pos2(col_rect.center().x - bar_w * 0.5, top_y),
                    egui::pos2(col_rect.center().x + bar_w * 0.5, bot_y),
                );
                let bar_color = if !band.enabled {
                    MUTED.gamma_multiply(0.5)
                } else if selected {
                    ACCENT
                } else {
                    TEXT_SECONDARY
                };
                painter.rect_filled(bar_rect, 2, bar_color);
                let hz_text = if band.hz >= 1000 {
                    format!("{}k", band.hz / 1000)
                } else {
                    format!("{}", band.hz)
                };
                painter.text(
                    egui::pos2(col_rect.center().x, chart_rect.bottom() - 10.0),
                    Align2::CENTER_CENTER,
                    hz_text,
                    FontId::new(10.5, theme::semibold()),
                    if selected { TEXT } else { MUTED },
                );
            }
        }
        ui.add_space(4.0);
        let previous = bands[self.band_index];
        let draft = self.band_draft.get_or_insert(previous);
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::DragValue::new(&mut draft.hz)
                    .range(20..=20_000)
                    .suffix(" Hz"),
            );
            ui.add(
                egui::DragValue::new(&mut draft.gain)
                    .range(-200..=200)
                    .custom_formatter(|gain, _| format!("{:.1} dB", gain / 10.0))
                    .custom_parser(|gain| {
                        gain.trim_end_matches(" dB")
                            .parse::<f64>()
                            .ok()
                            .map(|gain| gain * 10.0)
                    }),
            );
            ui.add(
                egui::DragValue::new(&mut draft.q)
                    .range(5..=50)
                    .custom_formatter(|q, _| format!("Q {:.1}", q / 10.0))
                    .custom_parser(|q| {
                        q.trim_start_matches("Q ")
                            .parse::<f64>()
                            .ok()
                            .map(|q| q * 10.0)
                    }),
            );
            if let Some(value) = options(
                ui,
                "band-filter",
                "滤波器",
                draft.filter,
                &[
                    (0, "关闭"),
                    (1, "峰值"),
                    (2, "高通"),
                    (3, "低通"),
                    (4, "低频搁架"),
                    (5, "高频搁架"),
                ],
            ) {
                draft.filter = value;
                draft.enabled = value != 0;
            }
        });
        ui.add_space(4.0);
        theme::action_compact(
            ui,
            "写入频段设置",
            Some(theme::Icon::Check),
            true,
            *draft != previous,
        )
        .clicked()
        .then_some(audio::Command::WriteBand(self.band_index as u8, *draft))
    }

    fn games(&mut self, ui: &mut Ui, devices: &[Device]) -> Option<Request> {
        card(ui, |ui| {
            ui.label(theme::heading("当前游戏的配置", 19.0));
            #[cfg(windows)]
            let automatic = true;
            #[cfg(target_os = "linux")]
            let automatic = game::automatic_profiles_available();
            let hint = if automatic {
                "游戏获得焦点时，ATK Hub 会应用为它指定的配置。游戏期间请保持 Hub 运行。"
            } else {
                "当前会话中可点击「应用」启用配置。X11 支持自动切换。"
            };
            ui.label(RichText::new(hint).size(13.0).color(TEXT_SECONDARY));
            if let Some(result) = &self.game_result {
                ui.add_space(4.0);
                match result {
                    Ok(text) => theme::notice_banner(ui, false, text),
                    Err(error) => theme::notice_banner(ui, true, error),
                };
            }
            if let Some(error) = &self.games_error {
                ui.add_space(4.0);
                theme::notice_banner(ui, true, error);
            }
            let choices: Vec<_> = devices
                .iter()
                .filter(|device| game::profiles(device).is_some())
                .collect();
            let mut request = None;
            ui.add_space(6.0);
            if choices.is_empty() {
                ui.label(
                    RichText::new(
                        "连接兼容的鼠标或耳机后即可添加游戏配置。",
                    )
                    .color(TEXT_SECONDARY),
                );
            } else {
                if !choices
                    .iter()
                    .any(|device| Some(device.id()) == self.game_product)
                {
                    self.game_product = Some(choices[0].id());
                }
                file_field(ui, &mut self.game_path, game::EXECUTABLE_HINT);
                let old = self.game_product;
                let name = choices
                    .iter()
                    .find(|device| Some(device.id()) == self.game_product)
                    .map_or("设备", |device| device.name.as_str());
                theme::setting_row(ui, "设备", None, |ui| {
                    egui::ComboBox::from_id_salt("game-device")
                        .width(210.0)
                        .selected_text(name)
                        .show_ui(ui, |ui| {
                            for device in &choices {
                                ui.selectable_value(
                                    &mut self.game_product,
                                    Some(device.id()),
                                    &device.name,
                                );
                            }
                        });
                });
                if old != self.game_product {
                    self.game_profile = 0;
                }
                if let Some(device) = choices
                    .iter()
                    .find(|device| Some(device.id()) == self.game_product)
                {
                    let values = game::profiles(device).unwrap();
                    let items: Vec<_> = values
                        .iter()
                        .copied()
                        .enumerate()
                        .map(|(index, title)| (index as u8, title))
                        .collect();
                    if let Some(value) =
                        options(ui, "game-profile", "配置", self.game_profile, &items)
                    {
                        self.game_profile = value;
                    }
                    ui.add_space(4.0);
                    if theme::action(
                        ui,
                        "保存关联",
                        Some(theme::Icon::Check),
                        true,
                        !self.game_path.trim().is_empty(),
                    )
                    .clicked()
                    {
                        let mut bindings = self.games.clone();
                        let path = file_path(&self.game_path);
                        let path = std::fs::canonicalize(&path).unwrap_or(path);
                        bindings.retain(|binding| !binding.applies_to(&path, device.id()));
                        bindings.push(game::Binding {
                            executable: path,
                            vendor: device.vendor,
                            product: device.product,
                            profile: self.game_profile,
                        });
                        request = Some(Request::SaveGames(bindings));
                    }
                }
            }
            if !self.games.is_empty() {
                theme::divider(ui);
                theme::section_label(ui, "已保存的关联");
                ui.add_space(4.0);
            }
            for (index, binding) in self.games.iter().enumerate() {
                let device = devices.iter().find(|device| device.id() == binding.id());
                let name = device.map_or_else(
                    || format!("ATK {}", binding.id()),
                    |device| device.name.clone(),
                );
                let profile = game::profile_names(binding.id())[usize::from(binding.profile)];
                Frame::new()
                    .fill(INSET)
                    .stroke(Stroke::new(1.0_f32, BORDER))
                    .corner_radius(6)
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(theme::heading(
                                    binding
                                        .executable
                                        .file_name()
                                        .unwrap_or_default()
                                        .to_string_lossy(),
                                    14.5,
                                ))
                                .on_hover_text(binding.executable.display().to_string());
                                ui.label(
                                    RichText::new(format!("{name} · {profile}"))
                                        .size(12.5)
                                        .color(TEXT_SECONDARY),
                                );
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if theme::action_compact(
                                    ui,
                                    "删除",
                                    Some(theme::Icon::Trash),
                                    false,
                                    true,
                                )
                                .clicked()
                                {
                                    let mut bindings = self.games.clone();
                                    bindings.remove(index);
                                    request = Some(Request::SaveGames(bindings));
                                }
                                #[cfg(target_os = "linux")]
                                if theme::action_compact(
                                    ui,
                                    "应用",
                                    Some(theme::Icon::Check),
                                    false,
                                    device.is_some(),
                                )
                                .clicked()
                                {
                                    request = Some(Request::ApplyGame(binding.clone()));
                                }
                            });
                        });
                    });
            }
            request
        })
    }
}

fn card<T>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> T) -> T {
    theme::panel()
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            content(ui)
        })
        .inner
}

fn file_path(value: &str) -> PathBuf {
    Path::new(value.trim().trim_matches('"')).to_owned()
}

fn file_field(ui: &mut Ui, value: &mut String, hint: &str) {
    if let Some(path) = ui.input(|input| {
        input
            .raw
            .dropped_files
            .last()
            .and_then(|file| file.path.clone())
    }) {
        *value = path.to_string_lossy().into_owned();
    }
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 144.0).max(90.0);
        ui.add_sized(
            [width, 30.0],
            egui::TextEdit::singleline(value).hint_text(hint),
        )
        .on_hover_text("也可将文件拖到窗口中");
        if theme::action_compact(ui, "选择文件", Some(theme::Icon::Folder), false, true)
            .clicked()
            && let Some(path) = choose_file(hint)
        {
            *value = path.to_string_lossy().into_owned();
        }
    });
}

pub(crate) fn choose_file(hint: &str) -> Option<PathBuf> {
    file_dialog(hint, None)
}

fn save_profile_file() -> Option<PathBuf> {
    file_dialog(
        "保存设备配置",
        Some(("ATK Hub Rust 配置", "json")),
    )
}

#[cfg(windows)]
fn file_dialog(hint: &str, save: Option<(&str, &str)>) -> Option<PathBuf> {
    let mut path = vec![0_u16; 32768];
    let title: Vec<_> = hint.encode_utf16().chain([0]).collect();
    let save_filter: Option<Vec<_>> = save.map(|(label, extension)| {
        format!("{label} (*.{extension})\0*.{extension}\0\0")
            .encode_utf16()
            .collect()
    });
    let extension: Option<Vec<_>> =
        save.map(|(_, extension)| extension.encode_utf16().chain([0]).collect());
    // The dialog uses the title and output buffer only during this call.
    let selected = unsafe {
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: GetActiveWindow(),
            lpstrFilter: save_filter
                .as_ref()
                .map_or(w!("所有文件\0*.*\0\0"), |filter| {
                    PCWSTR(filter.as_ptr())
                }),
            lpstrDefExt: extension
                .as_ref()
                .map_or(PCWSTR::null(), |extension| PCWSTR(extension.as_ptr())),
            lpstrTitle: PCWSTR(title.as_ptr()),
            lpstrFile: PWSTR(path.as_mut_ptr()),
            nMaxFile: path.len() as u32,
            Flags: OFN_EXPLORER
                | OFN_PATHMUSTEXIST
                | OFN_NOCHANGEDIR
                | if save.is_some() {
                    OFN_OVERWRITEPROMPT
                } else {
                    OFN_FILEMUSTEXIST
                },
            ..Default::default()
        };
        if save.is_some() {
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
        .as_bool()
    };
    selected.then(|| {
        let end = path
            .iter()
            .position(|&value| value == 0)
            .unwrap_or(path.len());
        PathBuf::from(OsString::from_wide(&path[..end]))
    })
}

#[cfg(target_os = "linux")]
fn file_dialog(hint: &str, save: Option<(&str, &str)>) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new().set_title(hint);
    if let Some((label, extension)) = save {
        dialog
            .add_filter(label, &[extension])
            .set_file_name(format!("atk-hub.{extension}"))
            .save_file()
    } else {
        dialog.pick_file()
    }
}

fn device_picker(ui: &mut Ui, id: &str, devices: &[&Device], product: &mut Option<u16>) {
    let name = devices
        .iter()
        .find(|device| Some(device.product) == *product)
        .map_or("设备", |device| device.name.as_str());
    egui::ComboBox::from_id_salt(id)
        .selected_text(name)
        .show_ui(ui, |ui| {
            for device in devices {
                ui.selectable_value(product, Some(device.product), &device.name);
            }
        });
}

fn options(ui: &mut Ui, id: &str, title: &str, previous: u8, choices: &[(u8, &str)]) -> Option<u8> {
    let mut value = previous;
    theme::setting_row(ui, title, None, |ui| {
        let label = choices
            .iter()
            .find_map(|&(code, title)| (code == value).then_some(title))
            .map_or_else(|| format!("代码 {value}"), str::to_owned);
        egui::ComboBox::from_id_salt(id)
            .width(200.0)
            .selected_text(label)
            .show_ui(ui, |ui| {
                for &(code, title) in choices {
                    ui.selectable_value(&mut value, code, title);
                }
            });
    });
    (previous != value).then_some(value)
}
