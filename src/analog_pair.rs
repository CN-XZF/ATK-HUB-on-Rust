use crate::{
    analog,
    devices::{Device, Result, Session},
    theme,
};
use eframe::egui::{self, RichText, Ui};

const SLOT_COUNT: u8 = 20;
const MODES: &[(u8, &str)] = &[
    (0, "关闭"),
    (1, "按压深度优先（RS）"),
    (2, "后按键优先（SOCD）"),
    (3, "第一键优先（SOCD）"),
    (4, "第二键优先（SOCD）"),
    (5, "同时按下时中和（SOCD）"),
];
type Report = [u8; 32];

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Pair {
    mode: u8,
    first: [u8; 2],
    second: [u8; 2],
}

#[derive(Clone, Copy)]
pub struct Slot {
    number: u8,
    raw: Report,
}

impl Slot {
    fn pair(self) -> Pair {
        Pair {
            mode: self.raw[7],
            first: [self.raw[13], self.raw[14]],
            second: [self.raw[15], self.raw[16]],
        }
    }
}

pub enum Command {
    Read(u8),
    Apply(Slot, Pair),
}

pub fn run(device: &Device, command: Command) -> Result<Slot> {
    let (rows, columns) =
        analog::matrix(device).ok_or("此型号不支持磁轴配对功能")?;
    let session = Session::open(device)?;
    match command {
        Command::Read(slot) => read(&session, slot),
        Command::Apply(before, after) => {
            let slot = before.number;
            if read(&session, slot)?.raw[..24] != before.raw[..24] {
                return Err("配对槽位的设置已更改，请重新读取。".into());
            }
            if before.pair().mode > 5
                || after.mode > 5
                || (before.pair().mode != 0 && before.raw[17] != 0)
            {
                return Err("编辑器支持主层的 RS 和 SOCD 按键配对".into());
            }
            if after.mode != 0 {
                if after.first == after.second {
                    return Err("请选择两个不同的按键".into());
                }
                for [row, col] in [after.first, after.second] {
                    if row >= rows || col >= columns {
                        return Err("按键超出矩阵范围".into());
                    }
                    let reply = session.keyboard_read(&[2, 150, 3, row, col], 5)?;
                    if !(1..=8000).contains(&u16::from_be_bytes([reply[5], reply[6]])) {
                        return Err("键盘未确认按键位置".into());
                    }
                }
                for other in (0..SLOT_COUNT).filter(|&id| id != slot) {
                    let stored = read(&session, other)?;
                    let pair = stored.pair();
                    if pair.mode != 0
                        && stored.raw[17] == 0
                        && [pair.first, pair.second]
                            .iter()
                            .any(|key| *key == after.first || *key == after.second)
                    {
                        return Err(format!("该按键已用于第 {} 组配对", other + 1));
                    }
                }
            }
            let mut desired = if before.pair().mode == 0 {
                [0; 32]
            } else {
                before.raw
            };
            desired[7] = after.mode;
            desired[13..15].copy_from_slice(&after.first);
            desired[15..17].copy_from_slice(&after.second);
            let applied = write(&session, slot, desired).and_then(|()| {
                let result = read(&session, slot)?;
                if verified(result.pair(), after) {
                    Ok(result)
                } else {
                    Err("键盘返回的配对设置与设定值不一致".into())
                }
            });
            match applied {
                Ok(result) => Ok(result),
                Err(error) => {
                    let restored = write(&session, slot, before.raw)
                        .and_then(|()| read(&session, slot))
                        .is_ok_and(|current| verified(current.pair(), before.pair()));
                    Err(if restored {
                        error
                    } else {
                        format!("{error}。请重新读取配对状态。")
                    })
                }
            }
        }
    }
}

fn verified(actual: Pair, desired: Pair) -> bool {
    actual == desired || (actual.mode == 0 && desired.mode == 0)
}

fn read(session: &Session, slot: u8) -> Result<Slot> {
    if slot >= SLOT_COUNT {
        return Err("配对槽位不存在".into());
    }
    let raw = session.keyboard_read(&[2, 150, 32, 0, 0, 1, slot, slot], 7)?;
    Ok(Slot { number: slot, raw })
}

fn write(session: &Session, slot: u8, mut report: Report) -> Result<()> {
    report[..7].copy_from_slice(&[3, 150, 32, 0, 0, 3, slot]);
    report[8] = slot;
    session.keyboard_matching(&report, 7)?;
    Ok(())
}

#[derive(Default)]
pub struct Editor {
    slot: u8,
    saved: Option<Slot>,
    draft: Pair,
}

impl Editor {
    pub fn set(&mut self, slot: Slot) {
        self.slot = slot.number;
        self.saved = Some(slot);
        self.draft = slot.pair();
    }

    pub fn dirty(&self) -> bool {
        self.saved.is_some_and(|slot| slot.pair() != self.draft)
    }

    pub fn show(&mut self, ui: &mut Ui, device: &Device) -> Option<Command> {
        let (rows, columns) = analog::matrix(device)?;
        theme::panel()
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(theme::heading("RS 和 SOCD 按键配对", 19.0));
                ui.add_space(4.0);
                let before = self.slot;
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("主层槽位")
                            .size(13.5)
                            .color(theme::TEXT_SECONDARY),
                    );
                    let dirty = self.dirty();
                    ui.add_enabled(
                        !dirty,
                        egui::DragValue::new(&mut self.slot)
                            .range(0..=SLOT_COUNT - 1)
                            .custom_formatter(|value, _| format!("{}", value as u8 + 1))
                            .custom_parser(|text| {
                                text.parse::<u8>()
                                    .ok()
                                    .and_then(|value| value.checked_sub(1))
                                    .map(f64::from)
                            }),
                    );
                    if self.slot != before {
                        self.saved = None;
                    }
                    if theme::action_compact(
                        ui,
                        "读取配对",
                        Some(theme::Icon::Reload),
                        false,
                        !self.dirty(),
                    )
                    .clicked()
                    {
                        return Some(Command::Read(self.slot));
                    }
                    None
                })
                .inner
                .or_else(|| {
                    let slot = self.saved?;
                    if slot.pair().mode > 5 || (slot.pair().mode != 0 && slot.raw[17] != 0) {
                        ui.label(
                            RichText::new("该槽位使用了其他模式或按键层。")
                                .color(theme::TEXT_SECONDARY),
                        );
                        return None;
                    }
                    theme::divider(ui);
                    theme::setting_row(ui, "配对模式", None, |ui| {
                        egui::ComboBox::from_id_salt("magnetic-pair-mode")
                            .width(210.0)
                            .selected_text(MODES[usize::from(self.draft.mode)].1)
                            .show_ui(ui, |ui| {
                                for &(mode, label) in MODES {
                                    ui.selectable_value(&mut self.draft.mode, mode, label);
                                }
                            });
                    });
                    if self.draft.mode != 0 {
                        for (index, position) in [&mut self.draft.first, &mut self.draft.second]
                            .into_iter()
                            .enumerate()
                        {
                            ui.push_id(index, |ui| {
                                theme::setting_row(ui, &format!("按键 {}", index + 1), None, |ui| {
                                    analog::dimension(ui, "row", "行", &mut position[0], rows);
                                    analog::dimension(
                                        ui,
                                        "column",
                                        "列",
                                        &mut position[1],
                                        columns,
                                    );
                                });
                            });
                        }
                    }
                    let dirty = self.dirty();
                    theme::divider(ui);
                    ui.horizontal_wrapped(|ui| {
                        let valid = self.draft.mode == 0 || self.draft.first != self.draft.second;
                        if theme::action(
                            ui,
                            "应用",
                            Some(theme::Icon::Check),
                            true,
                            dirty && valid,
                        )
                        .clicked()
                        {
                            return Some(Command::Apply(slot, self.draft));
                        }
                        if theme::action(ui, "取消", None, false, dirty).clicked() {
                            self.draft = slot.pair();
                        }
                        None
                    })
                    .inner
                })
            })
            .inner
    }
}
