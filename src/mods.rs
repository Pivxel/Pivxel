//! Lua (Luau) mods.
//!
//! A mod is a folder in the mods folder (`%APPDATA%\Pivxel\mods` on Windows)
//! holding a `main.lua` and an optional `mod.json` (name, author, version,
//! description). Pivxel runs `main.lua` once when mods load; the script
//! registers commands for the Mods menu with `pivxel.add_menu_command`.
//!
//! The scripting API is three functions:
//! - `pivxel.add_menu_command(label, fn, options?)`: add a Mods menu command
//!   (only while the mod loads). `options` may hold `shortcut`
//!   (e.g. "Ctrl+Shift+L", must use Ctrl or Alt) and `tooltip`.
//! - `pivxel.run_tool(name, args?)`: run any of Pivxel's MCP tools (the same
//!   ones Claude uses) and get its reply back as a table or string.
//! - `pivxel.show_status(text)`: show a message in the status bar.
//!
//! Every mod gets its own sandboxed Luau VM: no file, process or network
//! access, read-only globals, a memory cap and a time limit. A command runs
//! as one undo step, and if it fails everything it changed is rolled back.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use mlua::{Function, Lua, LuaSerdeExt, RegistryKey, Table, Value as LuaValue, VmState};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::canvas::SharedStudioState;

/// How long `main.lua` may run while the mod loads.
const LOAD_TIME_LIMIT: Duration = Duration::from_secs(2);
/// How long one menu command may run.
const RUN_TIME_LIMIT: Duration = Duration::from_secs(10);
/// Memory cap for each mod's VM.
const MEMORY_LIMIT: usize = 64 * 1024 * 1024;

/// The mods folder: `<config dir>/mods`.
pub fn mods_dir() -> Option<PathBuf> {
    crate::project::config_dir().map(|d| d.join("mods"))
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
struct ModManifest {
    name: Option<String>,
    author: String,
    version: String,
    description: String,
}

/// What the Mods menu shows about one mod.
#[derive(Clone, Debug)]
pub struct ModInfo {
    /// The mod's folder name.
    pub id: String,
    pub name: String,
    pub author: String,
    pub version: String,
    pub description: String,
    /// Why the mod failed to load, if it did.
    pub error: Option<String>,
}

/// A keyboard shortcut a mod asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// Lowercase key character.
    pub key: char,
}

impl Shortcut {
    /// Parse "Ctrl+Shift+L" style text. Mod shortcuts must use Ctrl or Alt so
    /// they can't take over single-key tool shortcuts.
    pub fn parse(text: &str) -> Result<Self, String> {
        let (mut ctrl, mut shift, mut alt, mut key) = (false, false, false, None);
        for part in text.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmd" => ctrl = true,
                "shift" => shift = true,
                "alt" | "option" => alt = true,
                k if k.chars().count() == 1 => key = k.chars().next(),
                _ => return Err(format!("unknown key '{}' in shortcut '{}'", part, text)),
            }
        }
        let key = key.ok_or_else(|| format!("shortcut '{}' has no key", text))?;
        if !key.is_ascii_alphanumeric() {
            return Err(format!("shortcut '{}' must end in a letter or digit", text));
        }
        if !ctrl && !alt {
            return Err(format!("shortcut '{}' must use Ctrl or Alt", text));
        }
        Ok(Self { ctrl, shift, alt, key })
    }

    /// Pivxel's own Ctrl shortcuts, which mods can't take. Pivxel matches
    /// those with any Shift/Alt, so Ctrl+Shift+S and Ctrl+Alt+S are taken too.
    pub fn is_reserved(&self) -> bool {
        self.ctrl && "nosezyacdxv0".contains(self.key)
    }

    pub fn label(&self) -> String {
        let mut s = String::new();
        if self.ctrl {
            s.push_str("Ctrl+");
        }
        if self.alt {
            s.push_str("Alt+");
        }
        if self.shift {
            s.push_str("Shift+");
        }
        s.push(self.key.to_ascii_uppercase());
        s
    }
}

/// A command a mod added to the Mods menu.
pub struct ModCommand {
    pub mod_index: usize,
    pub label: String,
    pub shortcut: Option<Shortcut>,
    pub tooltip: Option<String>,
    func: RegistryKey,
}

/// One row of the Mods menu.
#[derive(Clone, Debug, PartialEq)]
pub enum ModMenuEntry {
    /// A mod's name, shown above its commands.
    Header(String),
    /// A command: its index in `ModManager::commands`.
    Command { index: usize, label: String, shortcut: String, tooltip: Option<String> },
    /// A mod that failed to load.
    Broken { name: String, error: String },
}

struct LoadedMod {
    info: ModInfo,
    lua: Option<Lua>,
    status: Rc<RefCell<Option<String>>>,
    deadline: Rc<Cell<Instant>>,
}

struct PendingCommand {
    label: String,
    shortcut: Option<String>,
    tooltip: Option<String>,
    func: RegistryKey,
}

/// Loads mods and runs their commands.
pub struct ModManager {
    mods: Vec<LoadedMod>,
    pub commands: Vec<ModCommand>,
    /// Problems that didn't stop a mod loading (bad shortcuts, duplicates).
    pub warnings: Vec<String>,
    /// How long one command may run before it is stopped.
    pub run_time_limit: Duration,
}

impl Default for ModManager {
    fn default() -> Self {
        Self { mods: Vec::new(), commands: Vec::new(), warnings: Vec::new(), run_time_limit: RUN_TIME_LIMIT }
    }
}

impl ModManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mods(&self) -> impl Iterator<Item = &ModInfo> {
        self.mods.iter().map(|m| &m.info)
    }

    /// Load (or reload) every mod in `dir`. Returns a one-line summary.
    pub fn reload(&mut self, dir: &Path, state: &SharedStudioState) -> String {
        self.mods.clear();
        self.commands.clear();
        self.warnings.clear();

        let mut folders: Vec<PathBuf> = match std::fs::read_dir(dir) {
            Ok(rd) => rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.join("main.lua").is_file()).collect(),
            Err(_) => Vec::new(),
        };
        folders.sort();
        for folder in folders {
            self.load_mod(&folder, state);
        }

        let broken = self.mods.iter().filter(|m| m.info.error.is_some()).count();
        let mut msg = format!(
            "Loaded {} mod{} ({} command{})",
            self.mods.len() - broken,
            if self.mods.len() - broken == 1 { "" } else { "s" },
            self.commands.len(),
            if self.commands.len() == 1 { "" } else { "s" },
        );
        if broken > 0 {
            msg.push_str(&format!(", {} failed to load: see the Mods menu", broken));
        }
        if let Some(w) = self.warnings.first() {
            msg.push_str(&format!(". Warning: {}", w));
        }
        msg
    }

    fn load_mod(&mut self, folder: &Path, state: &SharedStudioState) {
        let id = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let manifest: ModManifest = std::fs::read_to_string(folder.join("mod.json"))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let info = ModInfo {
            id: id.clone(),
            name: manifest.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| id.clone()),
            author: manifest.author,
            version: manifest.version,
            description: manifest.description,
            error: None,
        };
        let status = Rc::new(RefCell::new(None));
        let deadline = Rc::new(Cell::new(Instant::now() + LOAD_TIME_LIMIT));
        let mod_index = self.mods.len();

        let source = match std::fs::read_to_string(folder.join("main.lua")) {
            Ok(s) => s,
            Err(e) => {
                self.mods.push(LoadedMod { info: ModInfo { error: Some(format!("can't read main.lua: {}", e)), ..info }, lua: None, status, deadline });
                return;
            }
        };

        let pending = Rc::new(RefCell::new(Vec::<PendingCommand>::new()));
        let loaded = new_sandboxed_lua(state.clone(), status.clone(), deadline.clone(), pending.clone()).and_then(|(lua, loading)| {
            deadline.set(Instant::now() + LOAD_TIME_LIMIT);
            let ran = lua.load(&source).set_name("=main.lua").exec();
            // Commands can't add more commands.
            loading.set(false);
            ran.map(|_| lua)
        });

        match loaded {
            Ok(lua) => {
                let mut seen: Vec<String> = Vec::new();
                for p in pending.borrow_mut().drain(..) {
                    if seen.contains(&p.label) {
                        self.warnings.push(format!("{}: command '{}' was added twice; the last one is kept", info.name, p.label));
                        self.commands.retain(|c| !(c.mod_index == mod_index && c.label == p.label));
                    }
                    seen.push(p.label.clone());
                    let shortcut = p.shortcut.as_deref().and_then(|text| match Shortcut::parse(text) {
                        Ok(s) if s.is_reserved() => {
                            self.warnings.push(format!("{}: {} is one of Pivxel's own shortcuts, so '{}' has none", info.name, s.label(), p.label));
                            None
                        }
                        Ok(s) if self.commands.iter().any(|c| c.shortcut == Some(s)) => {
                            self.warnings.push(format!("{}: {} is already used by another mod, so '{}' has none", info.name, s.label(), p.label));
                            None
                        }
                        Ok(s) => Some(s),
                        Err(e) => {
                            self.warnings.push(format!("{}: {}", info.name, e));
                            None
                        }
                    });
                    self.commands.push(ModCommand { mod_index, label: p.label, shortcut, tooltip: p.tooltip, func: p.func });
                }
                self.mods.push(LoadedMod { info, lua: Some(lua), status, deadline });
            }
            Err(e) => {
                self.mods.push(LoadedMod { info: ModInfo { error: Some(describe_error(&e)), ..info }, lua: None, status, deadline });
            }
        }
    }

    /// Run a command as one undo step. On error everything it changed is
    /// rolled back. Returns the status message to show.
    pub fn run(&self, index: usize, state: &SharedStudioState) -> Result<String, String> {
        let cmd = self.commands.get(index).ok_or("That mod command no longer exists")?;
        let m = &self.mods[cmd.mod_index];
        let lua = m.lua.as_ref().ok_or("That mod isn't loaded")?;
        let func: Function = lua.registry_value(&cmd.func).map_err(|e| describe_error(&e))?;

        *m.status.borrow_mut() = None;
        state.lock().map_err(|_| "Studio state lock poisoned")?.history.begin_group();
        m.deadline.set(Instant::now() + self.run_time_limit);
        let result = func.call::<()>(());

        let mut g = state.lock().map_err(|_| "Studio state lock poisoned")?;
        match result {
            Ok(()) => {
                g.history.end_group();
                g.revision += 1;
                drop(g);
                Ok(m.status.borrow_mut().take().unwrap_or_else(|| format!("Ran '{}'", cmd.label)))
            }
            Err(e) => {
                let rolled_back = {
                    let g = &mut *g;
                    g.history.abort_group(&mut g.doc)
                };
                g.revision += 1;
                drop(g);
                let mut msg = format!("{}: {}", m.info.name, describe_error(&e));
                if rolled_back {
                    msg.push_str(" (changes undone)");
                }
                Err(msg)
            }
        }
    }

    /// The command bound to a key press, if a mod asked for it.
    pub fn command_for_shortcut(&self, ctrl: bool, shift: bool, alt: bool, key: char) -> Option<usize> {
        let key = key.to_ascii_lowercase();
        self.commands.iter().position(|c| c.shortcut == Some(Shortcut { ctrl, shift, alt, key }))
    }

    /// Rows for the Mods menu, grouped by mod.
    pub fn menu_entries(&self) -> Vec<ModMenuEntry> {
        let mut out = Vec::new();
        for (i, m) in self.mods.iter().enumerate() {
            if let Some(err) = &m.info.error {
                out.push(ModMenuEntry::Broken { name: m.info.name.clone(), error: err.clone() });
                continue;
            }
            let cmds: Vec<(usize, &ModCommand)> = self.commands.iter().enumerate().filter(|(_, c)| c.mod_index == i).collect();
            if cmds.is_empty() {
                continue;
            }
            out.push(ModMenuEntry::Header(m.info.name.clone()));
            for (index, c) in cmds {
                out.push(ModMenuEntry::Command {
                    index,
                    label: c.label.clone(),
                    shortcut: c.shortcut.map(|s| s.label()).unwrap_or_default(),
                    tooltip: c.tooltip.clone(),
                });
            }
        }
        out
    }
}

/// A fresh Luau VM with the `pivxel` API, sandboxed. The flag it returns
/// allows `add_menu_command`; switch it off once main.lua has run.
fn new_sandboxed_lua(
    state: SharedStudioState,
    status: Rc<RefCell<Option<String>>>,
    deadline: Rc<Cell<Instant>>,
    pending: Rc<RefCell<Vec<PendingCommand>>>,
) -> mlua::Result<(Lua, Rc<Cell<bool>>)> {
    let lua = Lua::new();
    lua.set_memory_limit(MEMORY_LIMIT)?;
    {
        let deadline = deadline.clone();
        lua.set_interrupt(move |_| {
            if Instant::now() > deadline.get() {
                Err(mlua::Error::runtime("the script took too long and was stopped (is there an endless loop?)"))
            } else {
                Ok(VmState::Continue)
            }
        });
    }

    let api = lua.create_table()?;

    let loading = Rc::new(Cell::new(true));
    {
        let loading = loading.clone();
        api.set(
            "add_menu_command",
            lua.create_function(move |lua, (label, func, options): (String, Function, Option<Table>)| {
                if !loading.get() {
                    return Err(mlua::Error::runtime("add_menu_command only works while the mod loads, not inside a command"));
                }
                let label = label.trim().to_string();
                if label.is_empty() {
                    return Err(mlua::Error::runtime("add_menu_command needs a label"));
                }
                let (shortcut, tooltip) = match options {
                    Some(t) => (t.get::<Option<String>>("shortcut")?, t.get::<Option<String>>("tooltip")?),
                    None => (None, None),
                };
                pending.borrow_mut().push(PendingCommand { label, shortcut, tooltip, func: lua.create_registry_value(func)? });
                Ok(())
            })?,
        )?;
    }

    api.set(
        "run_tool",
        lua.create_function(move |lua, (name, args): (String, Option<LuaValue>)| {
            let args: Map<String, Value> = match args {
                None | Some(LuaValue::Nil) => Map::new(),
                Some(v) => match lua.from_value::<Value>(v)? {
                    Value::Object(m) => m,
                    Value::Array(a) if a.is_empty() => Map::new(),
                    _ => return Err(mlua::Error::runtime(format!("run_tool('{}'): arguments must be a table like {{ x = 1 }}", name))),
                },
            };
            match crate::mcp::handlers::run_tool(&name, args, &state) {
                Ok(v) => lua.to_value_with(&v, mlua::SerializeOptions::new().serialize_none_to_null(false).serialize_unit_to_null(false)),
                Err(e) => Err(mlua::Error::runtime(format!("run_tool('{}'): {}", name, e))),
            }
        })?,
    )?;

    {
        let status = status.clone();
        api.set(
            "show_status",
            lua.create_function(move |_, text: String| {
                *status.borrow_mut() = Some(text);
                Ok(())
            })?,
        )?;
    }

    // print() shows in the status bar too (there is no console to print to).
    lua.globals().set(
        "print",
        lua.create_function(move |_, args: mlua::Variadic<LuaValue>| {
            let text: Vec<String> = args.iter().map(|v| v.to_string().unwrap_or_else(|_| "?".into())).collect();
            *status.borrow_mut() = Some(text.join("\t"));
            Ok(())
        })?,
    )?;

    lua.globals().set("pivxel", api)?;
    // mlua gives Luau a require() that loads .lua files from disk: mods get no file access.
    lua.globals().set("require", LuaValue::Nil)?;
    // Read-only globals and libraries; each script gets its own environment.
    lua.sandbox(true)?;
    Ok((lua, loading))
}

/// Short, readable text for a Lua error (no Rust wrapper noise).
fn describe_error(e: &mlua::Error) -> String {
    match e {
        mlua::Error::CallbackError { cause, .. } => describe_error(cause),
        mlua::Error::RuntimeError(s) => s.lines().next().unwrap_or(s).to_string(),
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::MemoryError(_) => "the script used too much memory".to_string(),
        mlua::Error::FromLuaConversionError { from, to, message } => {
            format!("expected {} but got {}{}", to, from, message.as_deref().map(|m| format!(" ({})", m)).unwrap_or_default())
        }
        mlua::Error::BadArgument { to, pos, cause, .. } => {
            format!("bad argument #{} to {}: {}", pos, to.as_deref().unwrap_or("function"), describe_error(cause))
        }
        other => other.to_string().lines().next().unwrap_or_default().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{RgbaColor, StudioState};
    use std::sync::{Arc, Mutex};

    fn shared() -> SharedStudioState {
        Arc::new(Mutex::new(StudioState::new()))
    }

    /// Write mods into a fresh temp folder: (folder name, main.lua, mod.json).
    fn mods_folder(tag: &str, mods: &[(&str, &str, Option<&str>)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pivxel-mods-test-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (name, lua, json) in mods {
            let d = dir.join(name);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("main.lua"), lua).unwrap();
            if let Some(j) = json {
                std::fs::write(d.join("mod.json"), j).unwrap();
            }
        }
        dir
    }

    fn load(tag: &str, lua: &str) -> (ModManager, SharedStudioState) {
        let state = shared();
        let mut m = ModManager::new();
        m.reload(&mods_folder(tag, &[("m", lua, None)]), &state);
        (m, state)
    }

    #[test]
    fn command_runs_tools_as_one_undo_step() {
        let (m, state) = load("undo", r##"
            pivxel.add_menu_command("Two boxes", function()
              pivxel.run_tool("fill_rect", { x = 0, y = 0, w = 2, h = 2, hex = "#ff0000" })
              pivxel.run_tool("fill_rect", { x = 4, y = 4, w = 2, h = 2, hex = "#00ff00" })
              local s = pivxel.run_tool("get_canvas_state", { include_pixels = false })
              pivxel.show_status("canvas is " .. s.width .. " wide")
            end)
        "##);
        assert_eq!(m.commands.len(), 1);
        let before = state.lock().unwrap().history.undo_len();
        let msg = m.run(0, &state).unwrap();
        assert!(msg.starts_with("canvas is "), "{msg}");
        let mut g = state.lock().unwrap();
        assert_eq!(g.doc.get_pixel(0, 0), Some(RgbaColor::rgb(255, 0, 0)));
        assert_eq!(g.doc.get_pixel(4, 4), Some(RgbaColor::rgb(0, 255, 0)));
        assert_eq!(g.history.undo_len(), before + 1, "both fills are one undo step");
        g.undo();
        assert_ne!(g.doc.get_pixel(0, 0), Some(RgbaColor::rgb(255, 0, 0)));
        assert_ne!(g.doc.get_pixel(4, 4), Some(RgbaColor::rgb(0, 255, 0)));
    }

    #[test]
    fn failing_command_rolls_back() {
        let (m, state) = load("rollback", r##"
            pivxel.add_menu_command("Half done", function()
              pivxel.run_tool("fill_rect", { x = 0, y = 0, w = 2, h = 2, hex = "#ff0000" })
              pivxel.run_tool("no_such_tool", {})
            end)
        "##);
        let before = state.lock().unwrap().history.undo_len();
        let err = m.run(0, &state).unwrap_err();
        assert!(err.contains("no_such_tool") && err.contains("changes undone"), "{err}");
        let g = state.lock().unwrap();
        assert_ne!(g.doc.get_pixel(0, 0), Some(RgbaColor::rgb(255, 0, 0)));
        assert_eq!(g.history.undo_len(), before);
    }

    #[test]
    fn sandbox_blocks_files_processes_and_globals() {
        let (m, state) = load("sandbox", r#"
            pivxel.add_menu_command("Escape", function()
              assert(io == nil, "io is available")
              assert(os.execute == nil, "os.execute is available")
              assert(os.remove == nil, "os.remove is available")
              assert(require == nil, "require is available")
              assert(not pcall(function() return loadstring("return io")() end), "loadstring reaches io")
              local ok = pcall(function() pivxel.run_tool = nil end)
              assert(not ok, "pivxel table is writable")
              pivxel.show_status("sandboxed")
            end)
        "#);
        assert_eq!(m.run(0, &state).unwrap(), "sandboxed");
    }

    #[test]
    fn endless_loop_is_stopped() {
        let (mut m, state) = load("loop", r#"
            pivxel.add_menu_command("Spin", function() while true do end end)
        "#);
        m.run_time_limit = Duration::from_millis(300);
        let t = Instant::now();
        let err = m.run(0, &state).unwrap_err();
        assert!(err.contains("too long"), "{err}");
        assert!(t.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn endless_loop_while_loading_marks_mod_broken() {
        let (m, _) = load("loadloop", "while true do end");
        let entries = m.menu_entries();
        assert!(matches!(&entries[0], ModMenuEntry::Broken { error, .. } if error.contains("too long")), "{entries:?}");
    }

    #[test]
    fn commands_cannot_add_commands() {
        let (m, state) = load("nested", r#"
            pivxel.add_menu_command("Sneaky", function()
              pivxel.add_menu_command("Later", function() end)
            end)
        "#);
        assert!(m.run(0, &state).unwrap_err().contains("only works while the mod loads"));
        assert_eq!(m.commands.len(), 1);
    }

    #[test]
    fn syntax_error_shows_in_menu_with_line() {
        let (m, _) = load("syntax", "pivxel.add_menu_command('x', function()\n  local = 1\nend)");
        match &m.menu_entries()[0] {
            ModMenuEntry::Broken { error, .. } => assert!(error.contains("main.lua:2"), "{error}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn menu_groups_commands_under_mod_name_from_manifest() {
        let state = shared();
        let dir = mods_folder("menu", &[
            ("a-mod", "pivxel.add_menu_command('One', function() end, { shortcut = 'Ctrl+Shift+L', tooltip = 'Does one' })", Some(r#"{ "name": "Alpha Tools", "author": "me", "version": "1.0" }"#)),
            ("b-mod", "pivxel.add_menu_command('Two', function() end)", None),
        ]);
        let mut m = ModManager::new();
        let summary = m.reload(&dir, &state);
        assert_eq!(summary, "Loaded 2 mods (2 commands)");
        assert_eq!(m.menu_entries(), vec![
            ModMenuEntry::Header("Alpha Tools".into()),
            ModMenuEntry::Command { index: 0, label: "One".into(), shortcut: "Ctrl+Shift+L".into(), tooltip: Some("Does one".into()) },
            ModMenuEntry::Header("b-mod".into()),
            ModMenuEntry::Command { index: 1, label: "Two".into(), shortcut: String::new(), tooltip: None },
        ]);
        assert_eq!(m.command_for_shortcut(true, true, false, 'L'), Some(0));
        assert_eq!(m.command_for_shortcut(true, false, false, 'l'), None);
    }

    #[test]
    fn shortcuts_need_a_modifier_and_skip_pivxels_own() {
        assert!(Shortcut::parse("O").is_err());
        assert!(Shortcut::parse("Shift+O").is_err());
        assert!(Shortcut::parse("Ctrl+Banana").is_err());
        assert_eq!(Shortcut::parse("alt+shift+7").unwrap().label(), "Alt+Shift+7");
        assert!(Shortcut::parse("Ctrl+S").unwrap().is_reserved());
        assert!(Shortcut::parse("Ctrl+Shift+Z").unwrap().is_reserved());
        assert!(Shortcut::parse("Ctrl+Alt+S").unwrap().is_reserved());
        assert!(!Shortcut::parse("Ctrl+Shift+L").unwrap().is_reserved());
        assert!(!Shortcut::parse("Alt+S").unwrap().is_reserved());

        let (m, _) = load("reserved", "pivxel.add_menu_command('Save?', function() end, { shortcut = 'Ctrl+S' })");
        assert_eq!(m.commands[0].shortcut, None);
        assert!(m.warnings[0].contains("Pivxel's own shortcuts"), "{:?}", m.warnings);
    }

    #[test]
    fn history_group_keeps_first_snapshot_only() {
        use crate::canvas::history::History;
        use crate::canvas::document::CanvasDocument;
        let a = CanvasDocument::new_canvas(2, 2, RgbaColor::TRANSPARENT).unwrap();
        let mut h = History::new();
        h.begin_group();
        h.push(a.clone());
        h.push(CanvasDocument::new_canvas(3, 3, RgbaColor::TRANSPARENT).unwrap());
        h.end_group();
        assert_eq!(h.undo_len(), 1);
        assert_eq!(h.undo_stack[0].width, 2);
        h.push(a);
        assert_eq!(h.undo_len(), 2, "pushes after the group are normal again");
    }
}

#[cfg(test)]
mod example_mod_tests {
    use super::*;
    use crate::canvas::{RgbaColor, StudioState};
    use std::sync::{Arc, Mutex};

    /// Every example in examples/mods loads cleanly and every command runs.
    #[test]
    fn example_mods_load_and_run() {
        let state: SharedStudioState = Arc::new(Mutex::new(StudioState::new()));
        {
            let mut g = state.lock().unwrap();
            g.apply_fill_rect(2, 2, 3, 3, RgbaColor::rgb(200, 40, 40));
            g.doc.duplicate_frame();
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/mods");
        let mut m = ModManager::new();
        let summary = m.reload(&dir, &state);
        assert_eq!(summary, "Loaded 3 mods (5 commands)", "{:?}", m.menu_entries());
        assert!(m.warnings.is_empty(), "{:?}", m.warnings);
        for i in 0..m.commands.len() {
            let label = m.commands[i].label.clone();
            let msg = m.run(i, &state).unwrap_or_else(|e| panic!("'{label}' failed: {e}"));
            assert!(!msg.starts_with("Ran "), "'{label}' should report what it did: {msg}");
        }
    }
}
