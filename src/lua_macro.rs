use crate::{devices::Result, theme};
use eframe::egui::{self, RichText, Ui};
use piccolo::{Callback, CallbackReturn, Closure, Executor, Fuel, Lua, RuntimeError};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Copy)]
pub enum Mode {
    Mouse,
    Keyboard,
}

fn compile(source: &str, mode: Mode) -> Result<String> {
    if source.len() > 8192 {
        return Err("Lua 脚本超过 8 KB".into());
    }
    if source.contains("..") {
        return Err("Lua 宏支持用字符串字面量指定键名。无法使用 .. 和 ... 运算符。".into());
    }
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut lua = Lua::empty();
    let executor = lua
        .try_enter(|ctx| {
            let functions: &[&str] = match mode {
                Mode::Mouse => &["tap", "down", "up", "scroll"],
                Mode::Keyboard => &["tap", "down", "up", "wait"],
            };
            for &name in functions {
                let output = Rc::clone(&output);
                let callback = Callback::from_fn(&ctx, move |ctx, _, mut stack| {
                    let fail = |message| RuntimeError::from(std::io::Error::other(message));
                    let mut output = output.borrow_mut();
                    if output.len() >= 128 {
                        return Err(fail("Lua 宏包含过多操作").into());
                    }
                    if name == "wait" {
                        let delay = stack.consume::<u16>(ctx)?;
                        output.push(format!("wait {delay}"));
                    } else {
                        let (key, delay) = stack.consume::<(piccolo::String, Option<u16>)>(ctx)?;
                        let key = key.as_bytes();
                        if key.is_empty()
                            || key.len() > 24
                            || !key
                                .iter()
                                .all(|byte| byte.is_ascii_graphic() && *byte != b'#')
                        {
                            return Err(fail("键盘或鼠标按键名称无效").into());
                        }
                        let key = std::str::from_utf8(key).unwrap();
                        let delay = delay.unwrap_or(0);
                        match mode {
                            Mode::Mouse => output.push(format!("{name} {key} {delay}")),
                            Mode::Keyboard => {
                                let prefix = match name {
                                    "down" => "+",
                                    "up" => "-",
                                    _ => "",
                                };
                                output.push(format!("{prefix}{key}\nwait {delay}"));
                            }
                        }
                    }
                    Ok(CallbackReturn::Return)
                });
                ctx.set_global(name, callback)?;
            }
            let closure = Closure::load(ctx, None, source.as_bytes())?;
            Ok(ctx.stash(Executor::start(ctx, closure.into(), ())))
        })
        .map_err(|error| error.to_string())?;
    for _ in 0..24 {
        let mut fuel = Fuel::with(1024);
        let done = lua.enter(|ctx| ctx.fetch(&executor).step(ctx, &mut fuel));
        if lua.total_memory() > 4 * 1024 * 1024 {
            return Err("Lua 脚本超出内存限制".into());
        }
        if done {
            lua.try_enter(|ctx| ctx.fetch(&executor).take_result::<()>(ctx)?)
                .map_err(|error| error.to_string())?;
            return Ok(output.borrow().join("\n"));
        }
    }
    Err("Lua 脚本超出指令数量限制".into())
}

#[derive(Default)]
pub struct Editor {
    source: String,
    error: Option<String>,
}

impl Editor {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        mode: Mode,
        validate: impl Fn(&str) -> Result<()>,
    ) -> Option<String> {
        egui::CollapsingHeader::new("Lua 宏").show(ui, |ui| {
            let hint = match mode {
                Mode::Mouse => "tap(\"A\", 30), down(\"mouse:left\", 15), up(\"mouse:left\", 10), scroll(\"down\", 20)",
                Mode::Keyboard => "tap(\"A\", 30), down(\"A\"), up(\"A\"), wait(100)",
            };
            ui.label(RichText::new(hint).size(12.5).color(theme::TEXT_SECONDARY).monospace());
            ui.add(egui::TextEdit::multiline(&mut self.source).code_editor().desired_rows(4).desired_width(f32::INFINITY));
            let mut compiled = None;
            ui.horizontal_wrapped(|ui| {
                if theme::action_compact(ui, "打开 .lua", Some(theme::Icon::Folder), false, true).clicked()
                    && let Some(path) = crate::tools_page::choose_file("打开 Lua 宏")
                {
                    use std::io::Read;
                    let mut text = String::new();
                    self.error = std::fs::File::open(path).and_then(|file| file.take(8193).read_to_string(&mut text))
                        .map_err(|error| error.to_string()).and_then(|_| {
                            if text.len() > 8192 { return Err("Lua 脚本超过 8 KB".into()); }
                            self.source = text;
                            Ok(())
                        }).err();
                }
                if theme::action_compact(ui, "转入草稿", Some(theme::Icon::Check), true, !self.source.trim().is_empty()).clicked() {
                    match compile(&self.source, mode).and_then(|text| validate(&text).map(|()| text)) {
                        Ok(text) => {
                            self.error = None;
                            compiled = Some(text);
                        }
                        Err(error) => self.error = Some(error),
                    }
                }
            });
            if let Some(error) = &self.error {
                theme::notice_banner(ui, true, error);
            }
            compiled
        }).body_returned.flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_loops_without_io_and_stops_unbounded_scripts() {
        let source = r#"for i=1,3 do tap("A", i * 10) end"#;
        assert_eq!(
            compile(source, Mode::Mouse).unwrap(),
            "tap A 10\ntap A 20\ntap A 30"
        );
        assert_eq!(compile("wait(25)", Mode::Keyboard).unwrap(), "wait 25");
        assert!(compile("while true do end", Mode::Mouse).is_err());
        assert!(compile("local a = 'A'; while true do a = a .. a end", Mode::Mouse).is_err());
        assert!(compile("io.open('test')", Mode::Keyboard).is_err());
    }
}
