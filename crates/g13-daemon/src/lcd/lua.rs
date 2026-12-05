//! LCD applets written by users: Luau scripts (`<config>/applets/*.lua`).
//!
//! A script returns a table:
//!
//! ```lua
//! local n = 0
//! return {
//!   title = "Counter",                -- or { fr = "Compteur", en = "Counter" }
//!   keys = { "+1", "-1", "RESET", "" }, -- or a function(ctx) returning such a table
//!   key = function(k, ctx) ... end,    -- L1–L4 pressed (k = 1..4)
//!   draw = function(lcd, ctx) ... end, -- every frame (4 per second)
//! }
//! ```
//!
//! Safety: each script has its own Luau state in sandbox mode, with only the
//! safe standard libraries (no `io`, no `require`, no loading of code) and
//! nothing else than drawing on the screen and reading `ctx`. It cannot type
//! keys, read files or reach the network. Each call is cut after
//! [`CALL_BUDGET`] and the state may not use more than [`MEMORY_LIMIT`]: a
//! faulty script shows its error on the screen instead of blocking the G13.
//! Its full API is in `docs/APPLETS.md`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{Datelike, Timelike};
use g13_core::{G13LcdBuffer, LCD_WIDTH};
use mlua::{Function, Lua, Table, UserData, UserDataMethods, Value, VmState};

use super::i18n::Lang;
use super::{Applet, LcdAction, LcdContext};

/// One call of `draw` or `key` (and loading the script) may not run longer.
pub const CALL_BUDGET: Duration = Duration::from_millis(30);
pub const LOAD_BUDGET: Duration = Duration::from_millis(250);
/// Memory of one script.
pub const MEMORY_LIMIT: usize = 4 << 20;
/// Larger files are not loaded.
pub const MAX_SCRIPT_BYTES: u64 = 256 << 10;
/// At most this many scripts are loaded (the first ones by file name).
pub const MAX_SCRIPTS: usize = 32;
/// Text longer than this is cut (titles, labels, drawn text, `print`).
const MAX_TEXT: usize = 200;
/// Coordinates and sizes are clamped to this.
const MAX_COORD: i64 = 255;

/// Id of the applet of `file` (`"lua:clock2"` for `clock2.lua`).
pub fn applet_id(file: &Path) -> Option<String> {
    let stem = file.file_stem()?.to_str()?;
    Some(format!("lua:{stem}"))
}

/// Every `*.lua` of `dir` (none when it does not exist), sorted by file name.
pub fn scripts_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lua")))
        .collect();
    files.sort();
    files.truncate(MAX_SCRIPTS);
    files
}

fn cut(s: &str) -> String {
    s.chars().take(MAX_TEXT).collect()
}

fn coord(v: i64) -> usize {
    v.clamp(0, MAX_COORD) as usize
}

/// The screen as seen by a script (`lcd:text(…)`); drawn into, then copied out.
#[derive(Default)]
struct Canvas(G13LcdBuffer);

impl UserData for Canvas {
    fn add_methods<M: UserDataMethods<Self>>(m: &mut M) {
        m.add_method_mut("clear", |_, c, ()| {
            c.0.clear();
            Ok(())
        });
        m.add_method_mut("pixel", |_, c, (x, y, on): (i64, i64, Option<bool>)| {
            if x >= 0 && y >= 0 {
                c.0.set_pixel(coord(x), coord(y), on.unwrap_or(true));
            }
            Ok(())
        });
        m.add_method_mut("text", |_, c, (x, y, s, scale): (i64, i64, String, Option<i64>)| {
            c.0.draw_text_scaled(coord(x), coord(y), &cut(&s), scale.unwrap_or(1).clamp(1, 4) as usize);
            Ok(())
        });
        m.add_method_mut("center", |_, c, (y, s, scale): (i64, String, Option<i64>)| {
            let (s, scale) = (cut(&s), scale.unwrap_or(1).clamp(1, 4) as usize);
            let w = G13LcdBuffer::text_width(&s, scale).min(LCD_WIDTH);
            c.0.draw_text_scaled((LCD_WIDTH - w) / 2, coord(y), &s, scale);
            Ok(())
        });
        m.add_method("width", |_, _, (s, scale): (String, Option<i64>)| {
            Ok(G13LcdBuffer::text_width(&cut(&s), scale.unwrap_or(1).clamp(1, 4) as usize))
        });
        m.add_method_mut("rect", |_, c, (x, y, w, h, fill): (i64, i64, i64, i64, Option<bool>)| {
            if fill.unwrap_or(false) {
                c.0.fill_rect(coord(x), coord(y), coord(w), coord(h), true);
            } else {
                c.0.draw_rect(coord(x), coord(y), coord(w), coord(h));
            }
            Ok(())
        });
        m.add_method_mut("erase", |_, c, (x, y, w, h): (i64, i64, i64, i64)| {
            c.0.fill_rect(coord(x), coord(y), coord(w), coord(h), false);
            Ok(())
        });
        m.add_method_mut("invert", |_, c, (x, y, w, h): (i64, i64, i64, i64)| {
            c.0.invert_rect(coord(x), coord(y), coord(w), coord(h));
            Ok(())
        });
        m.add_method_mut("line", |_, c, (x, y, w): (i64, i64, i64)| {
            c.0.draw_hline(coord(x), coord(y), coord(w));
            Ok(())
        });
        m.add_method_mut("bar", |_, c, (x, y, w, h, ratio): (i64, i64, i64, i64, f64)| {
            c.0.draw_bar(coord(x), coord(y), coord(w), coord(h), ratio as f32);
            Ok(())
        });
        // the inverted 9-px bar of the built-in applets
        m.add_method_mut("header", |_, c, (left, right): (String, Option<String>)| {
            super::applets::header(&mut c.0, &cut(&left), &cut(&right.unwrap_or_default()));
            Ok(())
        });
    }
}

/// A script that runs, or why it does not.
enum State {
    Ready { lua: Lua, applet: Table, canvas: mlua::AnyUserData },
    Failed(String),
}

pub struct LuaApplet {
    id: String,
    file: PathBuf,
    /// Its `title`: plain, or per language.
    title: Title,
    state: State,
    /// End of the call in progress (read by the interrupt).
    deadline: Arc<Mutex<Instant>>,
    started: Instant,
}

#[derive(Debug, Clone, Default)]
struct Title {
    plain: String,
    by_lang: Vec<(String, String)>,
}

impl Title {
    fn get(&self, lang: Lang) -> String {
        let code = match lang {
            Lang::Fr => "fr",
            Lang::En => "en",
            Lang::De => "de",
            Lang::It => "it",
            Lang::Es => "es",
        };
        let pick = |c: &str| self.by_lang.iter().find(|(l, _)| l == c).map(|(_, t)| t.clone());
        pick(code).or_else(|| pick("en")).or_else(|| self.by_lang.first().map(|(_, t)| t.clone())).unwrap_or_else(|| self.plain.clone())
    }
}

impl LuaApplet {
    /// Load `file`. Never fails: a script that does not load becomes an applet
    /// showing its error (and the settings show it too).
    pub fn load(file: &Path) -> Self {
        let id = applet_id(file).unwrap_or_else(|| "lua:?".into());
        let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("script").to_string();
        let deadline = Arc::new(Mutex::new(Instant::now() + LOAD_BUDGET));
        let mut me = Self {
            id,
            file: file.to_path_buf(),
            title: Title { plain: stem, by_lang: Vec::new() },
            state: State::Failed(String::new()),
            deadline,
            started: Instant::now(),
        };
        me.state = match me.start() {
            Ok(s) => s,
            Err(e) => {
                log::warn!("LCD applet {}: {e}", me.file.display());
                State::Failed(e)
            }
        };
        me
    }

    fn start(&mut self) -> Result<State, String> {
        let meta = std::fs::metadata(&self.file).map_err(|e| e.to_string())?;
        if meta.len() > MAX_SCRIPT_BYTES {
            return Err(format!("script trop gros ({} Ko au plus)", MAX_SCRIPT_BYTES >> 10));
        }
        let source = std::fs::read_to_string(&self.file).map_err(|e| e.to_string())?;
        let lua = Lua::new();
        lua.set_memory_limit(MEMORY_LIMIT).map_err(|e| e.to_string())?;
        let deadline = self.deadline.clone();
        lua.set_interrupt(move |_| {
            if Instant::now() > *deadline.lock().unwrap() {
                return Err(mlua::Error::runtime("trop long : le script a dépassé son temps"));
            }
            Ok(VmState::Continue)
        });
        let g = lua.globals();
        // nothing that loads code or reaches outside the state
        for name in ["require", "loadstring", "load", "dofile", "loadfile", "getfenv", "setfenv", "collectgarbage", "debug"] {
            g.raw_set(name, Value::Nil).map_err(|e| e.to_string())?;
        }
        let tag = self.id.clone();
        let print = lua
            .create_function(move |_, args: mlua::MultiValue| {
                let line: Vec<String> = args.iter().map(|v| v.to_string().unwrap_or_default()).collect();
                log::info!("[{tag}] {}", cut(&line.join(" ")));
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        g.raw_set("print", print).map_err(|e| e.to_string())?;
        drop(g);
        lua.sandbox(true).map_err(|e| e.to_string())?;

        *self.deadline.lock().unwrap() = Instant::now() + LOAD_BUDGET;
        let name = format!("={}", self.file.file_name().and_then(|n| n.to_str()).unwrap_or("script"));
        let applet: Table = lua
            .load(source)
            .set_name(name)
            .eval()
            .map_err(|e| match e {
                mlua::Error::FromLuaConversionError { .. } => "le script doit finir par « return { … } »".to_string(),
                e => short(&e),
            })?;
        match applet.raw_get::<Value>("title").map_err(|e| e.to_string())? {
            Value::String(s) => self.title.plain = cut(&s.to_string_lossy()),
            Value::Table(t) => {
                for pair in t.pairs::<String, String>() {
                    let (l, s) = pair.map_err(|e| e.to_string())?;
                    self.title.by_lang.push((l, cut(&s)));
                }
            }
            _ => {}
        }
        let canvas = lua.create_userdata(Canvas::default()).map_err(|e| e.to_string())?;
        Ok(State::Ready { lua, applet, canvas })
    }

    /// The script's error, if it does not run.
    pub fn failure(&self) -> Option<&str> {
        match &self.state {
            State::Failed(e) => Some(e),
            State::Ready { .. } => None,
        }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    /// Call `applet[name](args…)` within the budget; an error stops the script.
    fn call(&mut self, name: &str, args: impl mlua::IntoLuaMulti) -> Option<Value> {
        let State::Ready { applet, .. } = &self.state else { return None };
        let f: Function = match applet.raw_get::<Value>(name) {
            Ok(Value::Function(f)) => f,
            _ => return None,
        };
        *self.deadline.lock().unwrap() = Instant::now() + CALL_BUDGET;
        match f.call::<Value>(args) {
            Ok(v) => Some(v),
            Err(e) => {
                let msg = short(&e);
                log::warn!("LCD applet {}: {msg}", self.file.display());
                self.state = State::Failed(msg);
                None
            }
        }
    }

    /// `ctx` as a Lua table (what a script may know).
    fn ctx_table(&self, ctx: &LcdContext<'_>) -> Option<Table> {
        let State::Ready { lua, .. } = &self.state else { return None };
        let build = || -> mlua::Result<Table> {
            let t = lua.create_table()?;
            let now = ctx.now;
            let time = lua.create_table()?;
            time.raw_set("hour", now.hour())?;
            time.raw_set("min", now.minute())?;
            time.raw_set("sec", now.second())?;
            time.raw_set("day", now.day())?;
            time.raw_set("month", now.month())?;
            time.raw_set("year", now.year())?;
            time.raw_set("weekday", now.weekday().number_from_monday())?;
            t.raw_set("time", time)?;
            t.raw_set("ms", ctx.mono.saturating_duration_since(self.started).as_millis() as f64)?;
            t.raw_set("frame", ctx.frame as f64)?;
            t.raw_set("lang", lang_code(ctx.lang))?;
            t.raw_set("profile", ctx.profile_name)?;
            t.raw_set("bank", ctx.bank)?;
            t.raw_set("game", ctx.game.filter(|_| ctx.game_matched))?;
            t.raw_set("cpu", ctx.sys.cpu as f64)?;
            let ram = if ctx.sys.mem_total > 0 { ctx.sys.mem_used as f64 * 100.0 / ctx.sys.mem_total as f64 } else { 0.0 };
            t.raw_set("ram", ram)?;
            if let Some((pct, charging)) = ctx.mouse_battery {
                t.raw_set("mouse_battery", pct)?;
                t.raw_set("mouse_charging", charging)?;
            }
            Ok(t)
        };
        build().ok()
    }
}

fn lang_code(lang: Lang) -> &'static str {
    match lang {
        Lang::Fr => "fr",
        Lang::En => "en",
        Lang::De => "de",
        Lang::It => "it",
        Lang::Es => "es",
    }
}

/// First line of a Lua error, without the long traceback.
fn short(e: &mlua::Error) -> String {
    let s = e.to_string();
    cut(s.lines().next().unwrap_or("erreur").trim())
}

/// Two lines of the error (the screen is small).
fn wrap(s: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in s.split_whitespace() {
        let last = lines.last_mut().unwrap();
        let next = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
        if G13LcdBuffer::text_width(&next, 1) <= width || last.is_empty() {
            *last = next;
        } else {
            lines.push(word.to_string());
        }
    }
    lines
}

impl Applet for LuaApplet {
    fn id(&self) -> &str {
        &self.id
    }

    fn title(&self) -> &'static str {
        "Script"
    }

    fn error(&self) -> Option<&str> {
        self.failure()
    }

    fn label(&self, lang: Lang) -> String {
        self.title.get(lang)
    }

    fn key_labels(&mut self, ctx: &LcdContext<'_>) -> [String; 4] {
        let mut out: [String; 4] = Default::default();
        let keys = match &self.state {
            State::Ready { applet, .. } => applet.raw_get::<Value>("keys").ok(),
            State::Failed(_) => None,
        };
        let table = match keys {
            Some(Value::Table(t)) => Some(t),
            Some(Value::Function(_)) => {
                let arg = self.ctx_table(ctx);
                match self.call("keys", arg) {
                    Some(Value::Table(t)) => Some(t),
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some(t) = table {
            for (i, slot) in out.iter_mut().enumerate() {
                if let Ok(s) = t.raw_get::<String>(i + 1) {
                    *slot = s.chars().take(7).collect();
                }
            }
        }
        out
    }

    fn on_key(&mut self, index: usize, ctx: &LcdContext<'_>) -> LcdAction {
        let arg = self.ctx_table(ctx);
        self.call("key", (index + 1, arg));
        LcdAction::None
    }

    fn render(&mut self, lcd: &mut G13LcdBuffer, ctx: &LcdContext<'_>) {
        if let State::Ready { canvas, .. } = &self.state {
            if let Ok(mut c) = canvas.borrow_mut::<Canvas>() {
                c.0.clear();
            }
            let canvas = canvas.clone();
            let arg = self.ctx_table(ctx);
            self.call("draw", (canvas.clone(), arg));
            // after an error the state (and the canvas with it) is gone: only read it while running
            if matches!(self.state, State::Ready { .. })
                && let Ok(c) = canvas.borrow::<Canvas>()
            {
                *lcd = c.0;
                return;
            }
            drop(canvas);
        }
        // not running: say why, so the author can fix it
        let msg = self.failure().unwrap_or_default().to_string();
        super::applets::header(lcd, "SCRIPT", &self.title.get(ctx.lang));
        for (i, line) in wrap(&msg, LCD_WIDTH - 4).iter().take(3).enumerate() {
            lcd.draw_text(2, 12 + i * 8, line);
        }

    }
}

#[cfg(test)]
mod tests;
