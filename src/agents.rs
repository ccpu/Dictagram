//! The AI agents on this PC that can use Dictagram: where each keeps its list of MCP servers, and
//! adding or removing ours there without touching anything else in the file.
use std::path::{Path, PathBuf};

use crate::json::{self, Node, quote};

/// Only an explicit opt-in counts. The upstream agent_server key defaulted to true.
pub fn enabled(settings: &str) -> bool {
    let mut values = settings.lines().filter_map(|line| line.strip_prefix("agent_integration="));
    values.next() == Some("true") && values.next().is_none()
}

/// The name our server and skill go by.
pub const NAME: &str = "dictagram";
const SKILL: &str = include_str!("../assets/skill/SKILL.md");

/// Every agent this knows, most common first.
pub const AGENTS: [(&str, &str); 18] = [
    ("claude", "Claude"),
    ("claude-code", "Claude Code"),
    ("codex", "Codex"),
    ("cursor", "Cursor"),
    ("vscode", "VS Code"),
    ("gemini", "Gemini CLI"),
    ("antigravity", "Antigravity"),
    ("windsurf", "Windsurf"),
    ("opencode", "OpenCode"),
    ("hermes", "Hermes"),
    ("grok", "Grok"),
    ("zed", "Zed"),
    ("cline", "Cline"),
    ("kilo", "Kilo Code"),
    ("qwen", "Qwen Code"),
    ("copilot", "Copilot CLI"),
    ("lmstudio", "LM Studio"),
    ("crush", "Crush"),
];

/// The user's folders, passed in so a test can use its own.
pub struct Roots {
    pub home: PathBuf,
    pub roaming: PathBuf,
    pub local: PathBuf,
    pub hermes: Option<PathBuf>,
    /// Program Files.
    pub files: PathBuf,
    /// The folders commands are looked up in.
    pub path: Vec<PathBuf>,
}

impl Roots {
    pub fn here() -> Roots {
        let dir = |key: &str| PathBuf::from(std::env::var_os(key).unwrap_or_else(|| ".".into()));
        Roots {
            home: dir("USERPROFILE"),
            roaming: dir("APPDATA"),
            local: dir("LOCALAPPDATA"),
            hermes: std::env::var_os("HERMES_HOME").map(PathBuf::from),
            files: dir("ProgramFiles"),
            path: std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default(),
        }
    }

    fn command(&self, name: &str) -> bool {
        // the editor's stand-in for Copilot is not Copilot CLI being installed
        self.path.iter().filter(|d| !d.to_string_lossy().contains("copilot-shim")).any(|d| ["exe", "cmd", "bat", "ps1"].iter().any(|x| d.join(format!("{name}.{x}")).is_file()))
    }
}

/// How one entry is written.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    /// command and args
    Plain,
    /// the same, with "type": "stdio"
    Stdio,
    /// "type": "local" and the whole command as one list
    Local,
    Copilot,
}

#[derive(PartialEq, Debug)]
enum Store {
    Json(Vec<&'static str>, Shape),
    /// Codex and Grok; the flag asks for a longer tool timeout than their minute.
    Toml(bool),
    Yaml,
}

struct Spot {
    found: bool,
    config: PathBuf,
    store: Store,
    skills: Option<PathBuf>,
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| format!("{} is not text", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// The first of these that is there, else the first.
fn first(paths: &[PathBuf]) -> PathBuf {
    paths.iter().find(|p| p.exists()).unwrap_or(&paths[0]).clone()
}

/// The newest installed copy of an editor extension.
pub fn extension(home: &Path, prefix: &str) -> Option<PathBuf> {
    [".vscode", ".vscode-insiders", ".cursor", ".windsurf", ".antigravity"].iter().find_map(|editor| {
        let all = std::fs::read_dir(home.join(editor).join("extensions")).ok()?.flatten();
        all.filter(|e| e.file_name().to_string_lossy().starts_with(prefix)).map(|e| e.path()).max()
    })
}

/// Where an agent keeps its list. `found` means the program itself is here: settings that an
/// uninstalled program left behind do not count.
fn spot(id: &str, r: &Roots) -> Option<Spot> {
    let has = |prefix: &str| extension(&r.home, prefix).is_some();
    let app = |exe: &str| [r.local.join("Programs"), r.files.clone()].iter().any(|d| d.join(exe).is_file());
    let home = |p: &str| p.split('/').fold(r.home.clone(), |d, s| d.join(s));
    let roaming = |p: &str| p.split('/').fold(r.roaming.clone(), |d, s| d.join(s));
    let local = |p: &str| p.split('/').fold(r.local.clone(), |d, s| d.join(s));
    let json = |key: &'static str, shape| Store::Json(vec![key], shape);
    let spot = |found: bool, config: PathBuf, store: Store, skills: Option<PathBuf>| Some(Spot { found, config, store, skills });
    match id {
        "claude" => {
            // the Store build keeps its own copy of AppData, which wins when it is there
            let packaged = local("Packages/Claude_pzs8sxrjxfjjc/LocalCache/Roaming/Claude/claude_desktop_config.json");
            let config = if packaged.is_file() { packaged } else { roaming("Claude/claude_desktop_config.json") };
            spot(r.local.join("AnthropicClaude/claude.exe").is_file() || local("Packages/Claude_pzs8sxrjxfjjc").is_dir(), config, json("mcpServers", Shape::Plain), None)
        }
        "claude-code" => spot(r.command("claude") || home(".local/bin/claude.exe").is_file() || has("anthropic.claude-code-"), home(".claude.json"), json("mcpServers", Shape::Stdio), Some(home(".claude/skills"))),
        "codex" => spot(r.command("codex") || local("Packages/OpenAI.Codex_2p2nqsd0c76g0").is_dir() || has("openai.chatgpt-"), home(".codex/config.toml"), Store::Toml(true), Some(home(".codex/skills"))),
        "cursor" => spot(r.command("cursor") || app("cursor/Cursor.exe"), home(".cursor/mcp.json"), json("mcpServers", Shape::Plain), Some(home(".cursor/skills"))),
        "vscode" => spot(r.command("code") || app("Microsoft VS Code/Code.exe"), roaming("Code/User/mcp.json"), json("servers", Shape::Stdio), Some(home(".copilot/skills"))),
        "gemini" => spot(r.command("gemini"), home(".gemini/settings.json"), json("mcpServers", Shape::Plain), Some(home(".gemini/skills"))),
        "antigravity" => spot(r.command("antigravity") || app("antigravity/Antigravity.exe"), home(".gemini/config/mcp_config.json"), json("mcpServers", Shape::Plain), Some(home(".gemini/antigravity/skills"))),
        "windsurf" => spot(r.command("windsurf") || app("Windsurf/Windsurf.exe"), home(".codeium/windsurf/mcp_config.json"), json("mcpServers", Shape::Plain), Some(home(".codeium/windsurf/skills"))),
        "opencode" => {
            let config = first(&[home(".config/opencode/opencode.json"), home(".config/opencode/opencode.jsonc")]);
            // newer versions group the list under "servers": follow what the file already does
            let grouped = read(&config).ok().flatten().is_some_and(|t| {
                json::parse(t.trim_start_matches('\u{feff}')).is_ok_and(|n| n.get("mcp").and_then(|m| m.get("servers")).is_some())
            });
            let key = if grouped { vec!["mcp", "servers"] } else { vec!["mcp"] };
            spot(r.command("opencode") || app("@opencode-aidesktop/opencode-desktop.exe"), config, Store::Json(key, Shape::Local), Some(home(".config/opencode/skills")))
        }
        "hermes" => {
            let dir = r.hermes.clone().unwrap_or_else(|| first(&[local("hermes"), home(".hermes")]));
            spot(r.command("hermes") || local("Packages/NousResearch.HermesBundled_e60prshbsznhj").is_dir(), dir.join("config.yaml"), Store::Yaml, Some(dir.join("skills")))
        }
        "grok" => spot(r.command("grok") || home(".grok/bin/grok.exe").is_file(), home(".grok/config.toml"), Store::Toml(false), Some(home(".grok/skills"))),
        "zed" => spot(r.command("zed") || app("Zed/Zed.exe"), roaming("Zed/settings.json"), json("context_servers", Shape::Plain), Some(home(".agents/skills"))),
        "cline" => {
            let code = roaming("Code/User/globalStorage/saoudrizwan.claude-dev");
            let config = if code.is_dir() { code.join("settings").join("cline_mcp_settings.json") } else { home(".cline/data/settings/cline_mcp_settings.json") };
            spot(r.command("cline") || has("saoudrizwan.claude-dev-"), config, json("mcpServers", Shape::Plain), Some(home(".cline/skills")))
        }
        "kilo" => spot(
            r.command("kilo") || r.command("kilocode") || has("kilocode.kilo-code-"),
            first(&[home(".config/kilo/kilo.jsonc"), home(".config/kilo/kilo.json")]),
            json("mcp", Shape::Local),
            Some(home(".kilocode/skills")),
        ),
        "qwen" => spot(r.command("qwen"), home(".qwen/settings.json"), json("mcpServers", Shape::Plain), Some(home(".qwen/skills"))),
        "copilot" => spot(r.command("copilot"), home(".copilot/mcp-config.json"), json("mcpServers", Shape::Copilot), Some(home(".copilot/skills"))),
        "lmstudio" => spot(r.command("lms") || app("LM Studio/LM Studio.exe"), home(".lmstudio/mcp.json"), json("mcpServers", Shape::Plain), None),
        "crush" => {
            let config = first(&[home(".config/crush/crush.json"), local("crush/crush.json")]);
            spot(r.command("crush"), config, json("mcp", Shape::Stdio), Some(home(".config/crush/skills")))
        }
        _ => None,
    }
}

fn entry(shape: Shape, cli: &str) -> String {
    let cli = quote(cli);
    match shape {
        Shape::Plain => format!("{{\n  \"command\": {cli},\n  \"args\": [\"mcp\"]\n}}"),
        Shape::Stdio => format!("{{\n  \"type\": \"stdio\",\n  \"command\": {cli},\n  \"args\": [\"mcp\"]\n}}"),
        Shape::Local => format!("{{\n  \"type\": \"local\",\n  \"command\": [{cli}, \"mcp\"],\n  \"enabled\": true\n}}"),
        Shape::Copilot => format!("{{\n  \"type\": \"local\",\n  \"command\": {cli},\n  \"args\": [\"mcp\"],\n  \"tools\": [\"*\"]\n}}"),
    }
}

// ---- TOML: our own [mcp_servers.dictagram] table, found and replaced by its header lines ----

fn toml_header(line: &str) -> Option<String> {
    let t = line.trim_start().strip_prefix('[')?;
    Some(t[..t.find(']')?].trim().replace(['"', '\''], ""))
}

fn toml_ours(name: &str) -> bool {
    name == "mcp_servers.dictagram" || name.starts_with("mcp_servers.dictagram.")
}

fn toml_without(text: &str) -> Result<String, String> {
    let mut out = String::new();
    let mut ours = false;
    let mut table = String::new();
    for line in text.split_inclusive('\n') {
        if let Some(name) = toml_header(line) {
            ours = toml_ours(&name);
            table = name;
        }
        let key = line.trim_start().replace(['"', '\'', ' '], "");
        // shapes that a table added at the end would break
        if (table.is_empty() && (key.starts_with("mcp_servers=") || key.starts_with("mcp_servers.dictagram"))) || (table == "mcp_servers" && key.starts_with("dictagram")) {
            return Err("mcp_servers is written in a way only a person should change".into());
        }
        if !ours {
            out.push_str(line);
        }
    }
    Ok(out)
}

fn toml_with(text: &str, cli: &str, long: bool) -> Result<String, String> {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let base = toml_without(text)?;
    // a literal string keeps the backslashes; only a name with an apostrophe needs escaping
    let path = if cli.contains('\'') { format!("\"{}\"", cli.replace('\\', "\\\\").replace('"', "\\\"")) } else { format!("'{cli}'") };
    let mut block = format!("[mcp_servers.{NAME}]{nl}command = {path}{nl}args = [\"mcp\"]{nl}");
    if long {
        block.push_str(&format!("tool_timeout_sec = 1800{nl}"));
    }
    let base = base.trim_end();
    Ok(if base.is_empty() { block } else { format!("{base}{nl}{nl}{block}") })
}

fn toml_command(text: &str) -> Option<String> {
    let mut ours = false;
    for line in text.lines() {
        if let Some(name) = toml_header(line) {
            ours = name == "mcp_servers.dictagram";
        } else if ours && let Some(v) = line.trim().strip_prefix("command").and_then(|v| v.trim_start().strip_prefix('=')) {
            let v = v.trim();
            return Some(match v.strip_prefix('\'') {
                Some(lit) => lit[..lit.find('\'').unwrap_or(lit.len())].to_string(),
                None => json::parse(v).ok()?.text()?.to_string(),
            });
        }
    }
    None
}

// ---- YAML: our block under mcp_servers, found by its indentation ----

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn yaml_blank(line: &str) -> bool {
    let t = line.trim();
    t.is_empty() || t.starts_with('#')
}

/// The lines of the file, where the `mcp_servers:` line is, and our block's line range.
fn yaml_find(lines: &[&str]) -> (Option<usize>, usize, Option<(usize, usize)>) {
    let Some(top) = lines.iter().position(|l| l.starts_with("mcp_servers:")) else { return (None, 2, None) };
    let end = lines.iter().enumerate().skip(top + 1).find(|(_, l)| !yaml_blank(l) && indent_of(l) == 0).map_or(lines.len(), |(i, _)| i);
    let step = lines[top + 1..end].iter().find(|l| !yaml_blank(l)).map_or(2, |l| indent_of(l)).max(1);
    let ours = (top + 1..end).find(|&i| {
        indent_of(lines[i]) == step && lines[i].trim().split(':').next().is_some_and(|k| k.trim_matches(['"', '\'']) == NAME)
    });
    let block = ours.map(|from| {
        let mut to = from + 1;
        for (i, line) in lines.iter().enumerate().take(end).skip(from + 1) {
            if yaml_blank(line) {
                continue;
            }
            if indent_of(line) <= step {
                break;
            }
            to = i + 1;
        }
        (from, to)
    });
    (Some(top), step, block)
}

fn yaml_without(text: &str) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    match yaml_find(&lines).2 {
        Some((from, to)) => lines[..from].iter().chain(&lines[to..]).copied().collect(),
        None => text.to_string(),
    }
}

fn yaml_with(text: &str, cli: &str) -> Result<String, String> {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut base = yaml_without(text);
    if !base.is_empty() && !base.ends_with('\n') {
        base.push_str(nl);
    }
    let lines: Vec<&str> = base.split_inclusive('\n').collect();
    let (top, step, _) = yaml_find(&lines);
    let pad = " ".repeat(step);
    let cli = cli.replace('\'', "''");
    let block = format!(
        "{pad}{NAME}:{nl}{pad}{pad}command: '{cli}'{nl}{pad}{pad}args:{nl}{pad}{pad}- mcp{nl}{pad}{pad}timeout: 1800{nl}{pad}{pad}enabled: true{nl}"
    );
    let Some(top) = top else { return Ok(format!("{base}mcp_servers:{nl}{block}")) };
    let value = lines[top].trim_end()["mcp_servers:".len()..].split('#').next().unwrap_or_default().trim().to_string();
    let head = match value.as_str() {
        "" => lines[top].to_string(),
        "{}" | "null" | "~" => format!("mcp_servers:{nl}"),
        _ => return Err("mcp_servers is written on one line: a person should change it".into()),
    };
    Ok(format!("{}{head}{block}{}", lines[..top].concat(), lines[top + 1..].concat()))
}

fn yaml_command(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let (from, to) = yaml_find(&lines).2?;
    lines[from..to].iter().find_map(|l| {
        let v = l.trim().strip_prefix("command:")?.trim();
        Some(match v.strip_prefix('\'') {
            Some(q) => q.strip_suffix('\'').unwrap_or(q).replace("''", "'"),
            None => v.trim_matches('"').to_string(),
        })
    })
}

// ---- the three of them ----

/// The program our entry in this file starts, if the file has one.
fn command_in(store: &Store, text: &str) -> Option<String> {
    let text = text.trim_start_matches('\u{feff}');
    match store {
        Store::Toml(_) => toml_command(text),
        Store::Yaml => yaml_command(text),
        Store::Json(key, _) => {
            let root = json::parse(text).ok()?;
            let ours = key.iter().try_fold(&root, |n, k| n.get(k))?.get(NAME)?;
            let command = ours.get("command");
            let text = command.and_then(Node::text).or_else(|| command?.items().first()?.text());
            Some(text.unwrap_or_default().to_string())
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum State {
    /// Not on this PC.
    Missing,
    /// Here, and Dictagram is not added to it.
    Ready,
    Connected,
    /// Added, but it starts a Dictagram that is somewhere else.
    Moved,
}

pub fn state(id: &str, r: &Roots, cli: &Path) -> State {
    let Some(s) = spot(id, r) else { return State::Missing };
    match read(&s.config).ok().flatten().and_then(|t| command_in(&s.store, &t)) {
        Some(c) if c.eq_ignore_ascii_case(&cli.to_string_lossy()) => State::Connected,
        Some(_) => State::Moved,
        None if s.found => State::Ready,
        None => State::Missing,
    }
}

/// The settings file of an agent, for showing where the change goes.
pub fn config_file(id: &str, r: &Roots) -> Option<PathBuf> {
    spot(id, r).map(|s| s.config)
}

/// The change goes to a new file which then takes the old one's place, so a crash leaves a whole
/// file either way. The first file we ever changed is kept beside it.
fn save(path: &Path, old: Option<&str>, new: &str) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("cannot write {}: {e}", path.display());
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    // a linked settings file stays a link
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let beside = |end: &str| {
        let mut name = real.file_name().unwrap_or_default().to_os_string();
        name.push(end);
        real.with_file_name(name)
    };
    let keep = beside(".before-dictagram");
    if old.is_some() && !keep.exists() {
        std::fs::copy(&real, &keep).map_err(fail)?;
    }
    let part = beside(".dictagram-tmp");
    std::fs::write(&part, new).map_err(fail)?;
    // the agent may have written meanwhile: then its file wins and the person tries again
    if read(path)?.as_deref() != old {
        let _ = std::fs::remove_file(&part);
        return Err(format!("{} changed while it was being updated, try again", path.display()));
    }
    std::fs::rename(&part, &real).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        fail(e)
    })
}

/// Runs `change` on the text of a settings file without its byte-order mark, and saves the result.
fn change(path: &Path, old: Option<&str>, change: impl FnOnce(&str) -> Result<Option<String>, String>) -> Result<(), String> {
    let text = old.unwrap_or_default();
    let body = text.trim_start_matches('\u{feff}');
    let mark = &text[..text.len() - body.len()];
    match change(body).map_err(|e| format!("{}: {e}", path.display()))? {
        Some(new) => save(path, old, &format!("{mark}{new}")),
        None => Ok(()),
    }
}

pub fn connect(id: &str, r: &Roots, cli: &Path) -> Result<(), String> {
    let s = spot(id, r).ok_or("unknown agent")?;
    if !s.found {
        return Err("it was not found on this PC".into());
    }
    let cli = cli.to_string_lossy().into_owned();
    let old = read(&s.config)?;
    change(&s.config, old.as_deref(), |text| {
        let new = match &s.store {
            Store::Toml(long) => toml_with(text, &cli, *long)?,
            Store::Yaml => yaml_with(text, &cli)?,
            Store::Json(key, shape) => json::put(text, key, NAME, &entry(*shape, &cli))?,
        };
        if command_in(&s.store, &new).as_deref() != Some(cli.as_str()) {
            return Err("the result did not read back, so nothing was changed".into());
        }
        Ok(Some(new))
    })?;
    if let Some(dir) = &s.skills {
        let dir = dir.join(NAME);
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot add the skill: {e}"))?;
        std::fs::write(dir.join("SKILL.md"), SKILL.replace("{CLI}", &cli)).map_err(|e| format!("cannot add the skill: {e}"))?;
    }
    Ok(())
}

pub fn disconnect(id: &str, r: &Roots) -> Result<(), String> {
    let s = spot(id, r).ok_or("unknown agent")?;
    if let Some(old) = read(&s.config)? {
        change(&s.config, Some(&old), |text| {
            let new = match &s.store {
                Store::Toml(_) if toml_command(text).is_some() => Some(toml_without(text)?),
                Store::Toml(_) => None,
                Store::Yaml => Some(yaml_without(text)).filter(|new| new != text),
                Store::Json(key, _) => json::cut(text, key, NAME)?,
            };
            Ok(new)
        })?;
    }
    // the skill goes too, unless another connected agent reads the same folder
    if let Some(dir) = &s.skills {
        let shared = AGENTS.iter().filter(|(other, _)| *other != id).filter_map(|(other, _)| spot(other, r)).any(|o| {
            o.skills.as_ref() == Some(dir) && read(&o.config).ok().flatten().is_some_and(|t| command_in(&o.store, &t).is_some())
        });
        let file = dir.join(NAME).join("SKILL.md");
        // only the file we wrote
        if !shared && std::fs::read_to_string(&file).is_ok_and(|t| t.starts_with("---\nname: dictagram") || t.starts_with("---\r\nname: dictagram")) {
            std::fs::remove_file(&file).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_dir(dir.join(NAME));
        }
    }
    Ok(())
}

/// After an update the agents that have us get the new skill, for the program their settings name.
pub fn refresh_skills(r: &Roots) {
    for (id, _) in AGENTS {
        let Some(s) = spot(id, r) else { continue };
        let Some(file) = s.skills.as_ref().map(|d| d.join(NAME).join("SKILL.md")) else { continue };
        let Some(cli) = read(&s.config).ok().flatten().and_then(|t| command_in(&s.store, &t)) else { continue };
        let Ok(old) = std::fs::read_to_string(&file) else { continue };
        let new = SKILL.replace("{CLI}", &cli);
        // only the file we wrote, and only for a program that is there
        if (old.starts_with("---\nname: dictagram") || old.starts_with("---\r\nname: dictagram")) && old != new && Path::new(&cli).is_file() {
            let _ = std::fs::write(file, new);
        }
    }
}

/// A portable copy keeps its skill file beside itself, with the way to it as it is today.
pub fn skill_beside(home: &Path) {
    let text = SKILL.replace("{CLI}", &home.join("dictagram-cli.exe").to_string_lossy());
    let file = home.join("SKILL.md");
    if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
        let _ = std::fs::write(file, text);
    }
}

/// For any other agent: the lines to paste into its settings by hand.
pub fn manual(cli: &Path) -> String {
    format!("{{\n  \"mcpServers\": {{\n    \"{NAME}\": {{\n      \"command\": {},\n      \"args\": [\"mcp\"]\n    }}\n  }}\n}}\n", quote(&cli.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn agent_access_fails_closed() {
        for settings in ["", "agent_server=true", "agent_integration=false", "agent_integration=1",
                         "agent_integration=true\nagent_integration=false"] {
            assert!(!super::enabled(settings));
        }
        assert!(super::enabled("history=false\r\nagent_integration=true\r\n"));
    }

    use super::*;

    fn sandbox(tag: &str) -> Roots {
        let top = std::env::temp_dir().join(format!("dictagram-agents-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        Roots { home: top.join("home"), roaming: top.join("roaming"), local: top.join("local"), hermes: None, files: top.join("files"), path: Vec::new() }
    }

    fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// The settings every agent starts with here, each holding something of its owner's.
    fn seed(r: &Roots, id: &str) -> (PathBuf, String) {
        let file = config_file(id, r).unwrap();
        let text = match spot(id, r).unwrap().store {
            Store::Toml(_) => "model = \"x\"\r\n\r\n[mcp_servers.mine]\r\ncommand = 'a'\r\n\r\n[profiles.p]\r\nk = 1\r\n".to_string(),
            Store::Yaml => "model:\n  default: x\nmcp_servers:\n  mine:\n    command: a\n    args:\n    - b\n# end\ncron: {}\n".to_string(),
            Store::Json(key, _) => {
                let mine = "{ \"command\": \"a\" }";
                let body = key.iter().rev().fold(format!("{{ \"mine\": {mine} }}"), |v, k| format!("{{ \"{k}\": {v} }}"));
                format!("\u{feff}// my file\n{body}\n")
            }
        };
        write(file.clone(), &text);
        (file, text)
    }

    #[test]
    fn settings_left_behind_do_not_count_as_installed() {
        let r = sandbox("left");
        for dir in [".claude", ".codex", ".cursor", ".gemini/antigravity", ".codeium/windsurf", ".qwen", ".lmstudio", ".cline", ".grok", ".config/opencode"] {
            std::fs::create_dir_all(r.home.join(dir)).unwrap();
        }
        for (id, _) in AGENTS {
            assert_eq!(state(id, &r, Path::new("x.exe")), State::Missing, "{id}");
        }
        let _ = std::fs::remove_dir_all(r.home.parent().unwrap());
    }

    #[test]
    fn every_agent_connects_and_leaves_no_trace_behind() {
        let mut r = sandbox("all");
        let cli = r.local.join("O'Neil کتاب").join("dictagram-cli.exe");
        // each program on the PATH, and the Claude app's package
        let bin = r.local.join("bin");
        for name in ["claude", "codex", "cursor", "code", "gemini", "antigravity", "windsurf", "opencode", "hermes", "grok", "zed", "cline", "kilo", "qwen", "copilot", "lms", "crush"] {
            write(bin.join(format!("{name}.cmd")), "");
        }
        r.path = vec![bin];
        std::fs::create_dir_all(r.local.join("Packages/Claude_pzs8sxrjxfjjc")).unwrap();
        for (id, _) in AGENTS {
            let (file, before) = seed(&r, id);
            assert_eq!(state(id, &r, &cli), State::Ready, "{id}");
            connect(id, &r, &cli).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert_eq!(state(id, &r, &cli), State::Connected, "{id}");
            assert_eq!(state(id, &r, Path::new("elsewhere.exe")), State::Moved, "{id}");
            connect(id, &r, &cli).unwrap();
            let after = std::fs::read_to_string(&file).unwrap();
            assert_eq!(after.matches("dictagram:").count() + after.matches("\"dictagram\":").count() + after.matches("mcp_servers.dictagram]").count(), 1, "{id}: {after}");
            assert!(after.contains("mine"), "{id}");
            disconnect(id, &r).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert_eq!(state(id, &r, &cli), State::Ready, "{id}");
            let back = std::fs::read_to_string(&file).unwrap();
            assert!(back.contains("mine") && !back.contains("dictagram-cli"), "{id}: {back}");
            if let Some(dir) = spot(id, &r).unwrap().skills {
                assert!(!dir.join(NAME).join("SKILL.md").exists(), "{id}");
            }
            let mut kept = file.file_name().unwrap().to_os_string();
            kept.push(".before-dictagram");
            assert_eq!(std::fs::read_to_string(file.with_file_name(kept)).unwrap(), before, "{id}");
            std::fs::remove_file(file).ok();
        }
        std::fs::remove_dir_all(r.home.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_shared_skill_stays_while_one_of_them_is_connected() {
        let mut r = sandbox("shared");
        r.path = vec![r.local.join("bin")];
        write(r.local.join("bin").join("code.cmd"), "");
        write(r.local.join("bin").join("copilot.cmd"), "");
        let cli = PathBuf::from("C:\\d\\dictagram-cli.exe");
        std::fs::create_dir_all(r.roaming.join("Code").join("User")).unwrap();
        write(r.home.join(".copilot").join("config.json"), "{}");
        connect("vscode", &r, &cli).unwrap();
        connect("copilot", &r, &cli).unwrap();
        let skill = r.home.join(".copilot").join("skills").join(NAME).join("SKILL.md");
        disconnect("vscode", &r).unwrap();
        assert!(skill.is_file());
        disconnect("copilot", &r).unwrap();
        assert!(!skill.exists());
        std::fs::remove_dir_all(r.home.parent().unwrap()).unwrap();
    }

    #[test]
    fn a_file_that_cannot_be_read_is_left_alone() {
        let mut r = sandbox("broken");
        // the program is here, so the refusal below is about its file
        r.path = vec![r.local.join("bin")];
        write(r.local.join("bin").join("cursor.cmd"), "");
        std::fs::create_dir_all(r.home.join(".cursor")).unwrap();
        write(r.home.join(".cursor").join("mcp.json"), "{ \"mcpServers\": { ");
        assert!(connect("cursor", &r, Path::new("d.exe")).is_err());
        assert_eq!(std::fs::read_to_string(r.home.join(".cursor").join("mcp.json")).unwrap(), "{ \"mcpServers\": { ");
        assert!(connect("zed", &r, Path::new("d.exe")).is_err(), "not installed");
        std::fs::remove_dir_all(r.home.parent().unwrap()).unwrap();
    }
}
