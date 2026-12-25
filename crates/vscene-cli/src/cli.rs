use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use serde_json::{json, Map, Value};
use vscene_win::pipe::request;

/// Controls vscene from the command line.
#[derive(Parser)]
#[command(name = "vscene", version)]
struct Cli {
    /// Print raw JSON instead of a table
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Start vscene in the background
    Start {
        /// Open the editor as well
        #[arg(long)]
        editor: bool,
    },
    /// Stop vscene
    Stop,
    /// Show displays, frame rates and problems
    Status,
    /// List windows and monitors that can be captured
    Sources,
    /// Manage displays
    #[command(subcommand)]
    Display(DisplayCmd),
    /// Manage scenes
    #[command(subcommand)]
    Scene(SceneCmd),
    /// Save and load complete setups
    #[command(subcommand)]
    Profile(ProfileCmd),
    /// Hide all outputs behind a neutral picture
    Privacy { state: Switch },
    /// Send any control command, e.g. `vscene call layer.update '{"scene":"a","id":"b","x":5}'`
    Call {
        command: String,
        #[arg(default_value = "{}")]
        payload: String,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Switch {
    On,
    Off,
}

#[derive(Subcommand)]
enum DisplayCmd {
    List,
    Create {
        #[arg(long)]
        name: String,
        #[command(flatten)]
        options: DisplayOptions,
    },
    /// Change an existing display
    Set {
        id: String,
        #[arg(long)]
        name: Option<String>,
        #[command(flatten)]
        options: DisplayOptions,
    },
    Remove {
        id: String,
    },
    /// Save the current picture as PNG
    Snapshot {
        id: String,
        path: PathBuf,
    },
}

#[derive(clap::Args)]
struct DisplayOptions {
    #[arg(long)]
    width: Option<u32>,
    #[arg(long)]
    height: Option<u32>,
    /// Frames per second
    #[arg(long)]
    refresh: Option<u32>,
    /// off, window, or monitor:<name> such as monitor:DISPLAY2 or monitor:virtual
    #[arg(long)]
    output: Option<String>,
}

impl DisplayOptions {
    fn fields(self, name: Option<String>) -> Map<String, Value> {
        let mut m = Map::new();
        let mut put = |k: &str, v: Option<Value>| {
            if let Some(v) = v {
                m.insert(k.into(), v);
            }
        };
        put("name", name.map(Into::into));
        put("width", self.width.map(Into::into));
        put("height", self.height.map(Into::into));
        put("refresh_den", self.refresh.map(|_| 1.into()));
        put("refresh_num", self.refresh.map(Into::into));
        put("output", self.output.map(Into::into));
        m
    }
}

#[derive(Subcommand)]
enum SceneCmd {
    List,
    Create {
        #[arg(long)]
        name: String,
        /// Display the scene belongs to (default: the first one)
        #[arg(long)]
        display: Option<String>,
    },
    Activate {
        id: String,
    },
    Delete {
        id: String,
    },
}

#[derive(Subcommand)]
enum ProfileCmd {
    List,
    Save {
        name: String,
    },
    /// Replace the current setup with a saved one
    Load {
        name: String,
    },
}

pub fn run() -> Result<()> {
    let cli = Cli::parse();
    let (command, payload, columns): (&str, Value, &[&str]) = match cli.command {
        Cmd::Start { editor } => return start(editor),
        Cmd::Stop => ("engine.stop", json!({}), &[]),
        Cmd::Status => ("engine.status", json!({}), &[]),
        Cmd::Sources => ("source.list", json!({}), &[]),
        Cmd::Privacy { state } => ("privacy.set", json!({ "enabled": matches!(state, Switch::On) }), &[]),
        Cmd::Call { command, payload } => {
            let payload = serde_json::from_str(&payload).context("the payload is not valid JSON")?;
            println!("{:#}", request(&command, payload)?);
            return Ok(());
        }
        Cmd::Display(c) => match c {
            DisplayCmd::List => {
                ("display.list", json!({}), &["id", "name", "width", "height", "refresh_num", "output", "active_scene"])
            }
            DisplayCmd::Create { name, options } => ("display.create", options.fields(Some(name)).into(), &[]),
            DisplayCmd::Set { id, name, options } => {
                let mut fields = options.fields(name);
                fields.insert("id".into(), id.into());
                ("display.configure", fields.into(), &[])
            }
            DisplayCmd::Remove { id } => ("display.remove", json!({ "id": id }), &[]),
            DisplayCmd::Snapshot { id, path } => {
                // The engine has another working directory.
                let path = std::path::absolute(path)?;
                ("display.snapshot", json!({ "id": id, "path": path }), &[])
            }
        },
        Cmd::Scene(c) => match c {
            SceneCmd::List => {
                ("scene.list", json!({}), &["id", "name", "target_display", "layers", "hotkey", "active"])
            }
            SceneCmd::Create { name, display } => {
                let mut p = json!({ "name": name });
                if let Some(d) = display {
                    p["target_display"] = d.into();
                }
                ("scene.create", p, &[])
            }
            SceneCmd::Activate { id } => ("scene.activate", json!({ "id": id }), &[]),
            SceneCmd::Delete { id } => ("scene.delete", json!({ "id": id }), &[]),
        },
        Cmd::Profile(c) => match c {
            ProfileCmd::List => ("profile.list", json!({}), &[]),
            ProfileCmd::Save { name } => ("profile.save", json!({ "name": name }), &[]),
            ProfileCmd::Load { name } => ("profile.load", json!({ "name": name }), &[]),
        },
    };
    let result = request(command, payload)?;
    if cli.json {
        println!("{result:#}");
        return Ok(());
    }
    match (command, &result) {
        ("engine.status", v) => status(v),
        ("source.list", v) => {
            table(&v["monitors"], &["device", "name", "adapter", "width", "height", "primary", "is_virtual"]);
            println!();
            table(&v["windows"], &["process", "title"]);
        }
        (_, Value::Array(_)) => table(&result, columns),
        (_, Value::Object(m)) if m.is_empty() => println!("ok"),
        (_, Value::Object(m)) => {
            let fields: Vec<_> = m.iter().map(|(k, v)| format!("{k}: {}", plain(v))).collect();
            println!("{}", fields.join(", "));
        }
        (_, v) => println!("{v:#}"),
    }
    Ok(())
}

fn start(editor: bool) -> Result<()> {
    const DETACHED_PROCESS: u32 = 8;
    if request("engine.status", json!({})).is_ok() {
        if editor {
            request("ui.show", json!({}))?;
        }
        println!("vscene is already running");
        return Ok(());
    }
    let app = std::env::current_exe()?.with_file_name("vscene-app.exe");
    let mut command = Command::new(&app);
    if !editor {
        command.arg("--minimized");
    }
    command.creation_flags(DETACHED_PROCESS).spawn().with_context(|| format!("starting {}", app.display()))?;
    for _ in 0..100 {
        std::thread::sleep(Duration::from_millis(100));
        if request("engine.status", json!({})).is_ok() {
            println!("vscene started");
            return Ok(());
        }
    }
    bail!("vscene did not answer within 10 seconds")
}

fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "-".into(),
        Value::Bool(b) => if *b { "yes" } else { "no" }.into(),
        v => v.to_string(),
    }
}

fn status(v: &Value) {
    println!("vscene {}  GPU: {}  privacy: {}", plain(&v["version"]), plain(&v["gpu"]), plain(&v["privacy"]));
    if let Some(e) = v["error"].as_str() {
        println!("problem: {e}");
    }
    for (id, d) in v["displays"].as_object().into_iter().flatten() {
        println!(
            "display {id}: scene {}, {:.0} fps, {:.2} ms per frame, output: {}",
            plain(&d["scene"]),
            d["fps"].as_f64().unwrap_or_default(),
            d["frame_ms"].as_f64().unwrap_or_default(),
            plain(&d["output"]),
        );
    }
    for (id, e) in v["layers"].as_object().into_iter().flatten() {
        println!("layer {id}: {}", plain(e));
    }
}

/// Prints objects as aligned columns, other values one per line.
fn table(rows: &Value, columns: &[&str]) {
    let rows = rows.as_array().map(Vec::as_slice).unwrap_or_default();
    if columns.is_empty() {
        rows.iter().for_each(|r| println!("{}", plain(r)));
        return;
    }
    let mut lines: Vec<Vec<String>> = vec![columns.iter().map(|c| c.to_uppercase()).collect()];
    lines.extend(rows.iter().map(|r| columns.iter().map(|c| plain(&r[*c])).collect()));
    let width = |i: usize| lines.iter().map(|l| l[i].chars().count()).max().unwrap_or(0);
    let widths: Vec<_> = (0..columns.len()).map(width).collect();
    for l in &lines {
        let cells: Vec<_> = l.iter().zip(&widths).map(|(c, w)| format!("{c:<w$}")).collect();
        println!("{}", cells.join("  ").trim_end());
    }
}
