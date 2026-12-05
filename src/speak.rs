//! English speech through Piper.
//!
//! Piper streams raw audio on stdout, and a system player reads it from the
//! other end of the pipe. Both run in the foreground, so Ctrl-C stops the voice
//! and the exit status stays honest; nothing is written to a temporary file or
//! left running.
//!
//! On Unix the two children get their own process group, so the terminal does
//! not push SIGINT into Piper's Python interpreter. A handler stops the group
//! and exits 130 instead, which keeps Ctrl-C free of tracebacks.

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

#[cfg(unix)]
use std::os::unix::process::CommandExt;

const PIPER: &str = "piper";
const DEFAULT_VOICE: &str = "en_GB-jenny_dioco-medium.onnx";
const DEFAULT_SAMPLE_RATE: u32 = 22_050;
const MISSING: &str = "piper is not installed; install piper-tts to use --speak";

pub fn say(text: &str, voice: Option<&Path>) -> Result<(), String> {
    let voice = voice.map(Path::to_path_buf).unwrap_or_else(default_voice);
    if !voice.is_file() {
        return Err(format!(
            "voice not found at {}; download {DEFAULT_VOICE} and its .json file there",
            voice.display()
        ));
    }

    #[cfg(unix)]
    interrupt::install()?;

    let mut command = piper_command(&voice);
    #[cfg(unix)]
    command.process_group(0);
    let mut piper = command.spawn().map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => MISSING.to_string(),
        _ => format!("cannot start {PIPER}: {error}"),
    })?;
    #[cfg(unix)]
    interrupt::track(piper.id());

    let stdout = piper
        .stdout
        .take()
        .expect("piper stdout is piped in piper_command");
    let mut command = player(sample_rate(&voice))?;
    #[cfg(unix)]
    command.process_group(i32::try_from(piper.id()).unwrap_or(0));
    let mut playback = command
        .stdin(Stdio::from(stdout))
        .spawn()
        .map_err(|error| format!("cannot start the audio player: {error}"))?;

    if let Some(mut stdin) = piper.stdin.take() {
        // Piper can stop reading before the text ends, and that is not a
        // failure; it only means the voice finished early.
        match stdin.write_all(text.as_bytes()) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {}
            Err(error) => {
                let _ = piper.kill();
                let _ = playback.kill();
                return Err(format!("cannot send text to {PIPER}: {error}"));
            }
        }
    }

    let status = wait(&mut piper, PIPER)?;
    if !status.success() {
        let _ = playback.kill();
        return Err(format!("{PIPER} exited with {status}"));
    }

    let status = wait(&mut playback, "the audio player")?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("the audio player exited with {status}"))
    }
}

fn wait(child: &mut Child, name: &str) -> Result<std::process::ExitStatus, String> {
    child
        .wait()
        .map_err(|error| format!("could not wait for {name}: {error}"))
}

fn piper_command(voice: &Path) -> Command {
    let mut command = Command::new(PIPER);
    command
        .arg("-m")
        .arg(voice)
        .args(["--output_raw"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    command
}

/// The voice JSON sits next to the model and records the rate Piper emits, so
/// the player does not have to guess it from the raw stream.
fn sample_rate(voice: &Path) -> u32 {
    let config = voice.with_extension("onnx.json");
    fs::read_to_string(config)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|value| value["audio"]["sample_rate"].as_u64())
        .and_then(|rate| u32::try_from(rate).ok())
        .filter(|rate| *rate > 0)
        .unwrap_or(DEFAULT_SAMPLE_RATE)
}

fn player(rate: u32) -> Result<Command, String> {
    let rate = rate.to_string();
    for name in ["pw-play", "aplay"] {
        if on_path(name) {
            let mut command = Command::new(name);
            if name == "pw-play" {
                command.args([
                    "--raw",
                    "--format",
                    "s16",
                    "--rate",
                    &rate,
                    "--channels",
                    "1",
                    "-",
                ]);
            } else {
                command.args([
                    "-q", "-t", "raw", "-f", "S16_LE", "-r", &rate, "-c", "1", "-",
                ]);
            }
            return Ok(command);
        }
    }
    Err("no audio player found; install PipeWire or alsa-utils to use --speak".to_string())
}

fn on_path(name: &str) -> bool {
    env::var_os("PATH").is_some_and(|paths| {
        env::split_paths(&paths).any(|directory| directory.join(name).is_file())
    })
}

fn default_voice() -> PathBuf {
    data_home().join("wiki").join("voices").join(DEFAULT_VOICE)
}

fn data_home() -> PathBuf {
    if let Some(path) = env::var_os("XDG_DATA_HOME")
        && !path.is_empty()
    {
        return PathBuf::from(path);
    }
    env::var_os("HOME")
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .map(|home| home.join(".local/share"))
        .unwrap_or_else(|| PathBuf::from(".local/share"))
}

#[cfg(unix)]
mod interrupt {
    use std::process;
    use std::sync::atomic::{AtomicI32, Ordering};

    use nix::sys::signal::{Signal, kill};
    use nix::unistd::Pid;

    static GROUP: AtomicI32 = AtomicI32::new(0);

    pub fn install() -> Result<(), String> {
        ctrlc::set_handler(|| {
            let group = GROUP.load(Ordering::SeqCst);
            if group > 0 {
                let _ = kill(Pid::from_raw(-group), Signal::SIGTERM);
            }
            process::exit(130);
        })
        .map_err(|error| format!("cannot handle Ctrl-C: {error}"))
    }

    pub fn track(group: u32) {
        GROUP.store(i32::try_from(group).unwrap_or(0), Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_english_with_piper() {
        let voice = Path::new("/voices/en_GB-jenny_dioco-medium.onnx");
        let command = piper_command(voice);
        assert_eq!(command.get_program(), PIPER);
        let arguments: Vec<String> = command
            .get_args()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            arguments,
            [
                "-m",
                "/voices/en_GB-jenny_dioco-medium.onnx",
                "--output_raw"
            ]
        );
    }

    #[test]
    fn reads_the_sample_rate_from_the_voice_config() {
        let directory = env::temp_dir().join(format!("wiki-speak-test-{}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        let voice = directory.join("voice.onnx");
        fs::write(
            voice.with_extension("onnx.json"),
            r#"{"audio": {"sample_rate": 16000}}"#,
        )
        .unwrap();

        assert_eq!(sample_rate(&voice), 16_000);
        assert_eq!(sample_rate(Path::new("/missing/voice.onnx")), 22_050);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn defaults_to_the_jenny_voice() {
        assert!(default_voice().ends_with("wiki/voices/en_GB-jenny_dioco-medium.onnx"));
    }
}
