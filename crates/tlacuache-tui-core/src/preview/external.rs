//! Previews that need an external program: PDF text (pdftotext) and
//! audio/video metadata (ffprobe)

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Longest an external previewer may run
pub const TIMEOUT: Duration = Duration::from_secs(3);

/// Why an external previewer gave no output
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExternalError {
    /// The program is not installed
    Missing,
    /// It ran longer than allowed and was killed
    Timeout,
    /// It failed (message for the user)
    Failed(String),
}

/// Run `command` and return at most `max_bytes` of its stdout, killing it
/// after `timeout`
pub fn run_with_timeout(
    mut command: Command,
    timeout: Duration,
    max_bytes: usize,
) -> Result<Vec<u8>, ExternalError> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => ExternalError::Missing,
            _ => ExternalError::Failed(e.to_string()),
        })?;

    // Read in a thread so a full pipe never blocks the child past the timeout
    let mut stdout = child.stdout.take().expect("stdout is piped");
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = (&mut stdout).take(max_bytes as u64).read_to_end(&mut out);
        // Drain the rest so the child is not blocked writing
        let _ = std::io::copy(&mut stdout, &mut std::io::sink());
        out
    });

    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ExternalError::Timeout);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(ExternalError::Failed(e.to_string())),
        }
    };
    let out = reader.join().unwrap_or_default();
    if status.success() || !out.is_empty() {
        Ok(out)
    } else {
        Err(ExternalError::Failed(format!("terminó con {}", status)))
    }
}

/// Absolute path, so a name starting with `-` is never read as an option
fn absolute(path: &Path) -> PathBuf {
    path.canonicalize()
        .unwrap_or_else(|_| std::env::current_dir().unwrap_or_default().join(path))
}

/// `pdftotext` for the first pages of `path`, text to stdout
pub fn pdf_command(path: &Path) -> Command {
    let mut command = Command::new("pdftotext");
    command
        .args(["-l", "5", "-layout"])
        .arg(absolute(path))
        .arg("-");
    command
}

/// `ffprobe` printing format and streams of `path` as JSON
pub fn ffprobe_command(path: &Path) -> Command {
    let mut command = Command::new("ffprobe");
    command
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(absolute(path));
    command
}

/// Readable `(label, value)` rows from ffprobe's JSON
pub fn describe_media(json: &str) -> Option<Vec<(String, String)>> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let format = &value["format"];
    let mut rows = Vec::new();

    if let Some(seconds) = format["duration"]
        .as_str()
        .and_then(|d| d.parse::<f64>().ok())
    {
        rows.push(("Duración".to_string(), format_duration(seconds)));
    }
    if let Some(name) = format["format_long_name"]
        .as_str()
        .or(format["format_name"].as_str())
    {
        rows.push(("Formato".to_string(), name.to_string()));
    }
    for stream in value["streams"].as_array().into_iter().flatten() {
        let codec = stream["codec_name"].as_str().unwrap_or("?");
        match stream["codec_type"].as_str() {
            Some("video") => {
                let mut text = codec.to_string();
                if let (Some(w), Some(h)) = (stream["width"].as_u64(), stream["height"].as_u64()) {
                    text.push_str(&format!(" · {}×{}", w, h));
                }
                rows.push(("Video".to_string(), text));
            }
            Some("audio") => {
                let mut text = codec.to_string();
                if let Some(channels) = stream["channels"].as_u64() {
                    text.push_str(&format!(
                        " · {} canal{}",
                        channels,
                        if channels == 1 { "" } else { "es" }
                    ));
                }
                if let Some(rate) = stream["sample_rate"]
                    .as_str()
                    .and_then(|r| r.parse::<f64>().ok())
                {
                    text.push_str(&format!(" · {} kHz", rate / 1000.0));
                }
                rows.push(("Audio".to_string(), text));
            }
            Some("subtitle") => rows.push(("Subtítulos".to_string(), codec.to_string())),
            _ => {}
        }
    }
    if let Some(bits) = format["bit_rate"]
        .as_str()
        .and_then(|b| b.parse::<f64>().ok())
    {
        rows.push(("Bitrate".to_string(), format!("{:.0} kb/s", bits / 1000.0)));
    }
    Some(rows)
}

/// `1:02:03` or `2:03`
fn format_duration(seconds: f64) -> String {
    let total = seconds.round() as u64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{}:{:02}:{:02}", h, m, s)
    } else {
        format!("{}:{:02}", m, s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_and_timeout() {
        let mut echo = Command::new("printf");
        echo.arg("hola");
        assert_eq!(run_with_timeout(echo, TIMEOUT, 100).unwrap(), b"hola");

        let mut long = Command::new("printf");
        long.arg("abcdef");
        assert_eq!(run_with_timeout(long, TIMEOUT, 3).unwrap(), b"abc");

        let mut sleep = Command::new("sleep");
        sleep.arg("5");
        let started = Instant::now();
        assert_eq!(
            run_with_timeout(sleep, Duration::from_millis(100), 10),
            Err(ExternalError::Timeout)
        );
        assert!(started.elapsed() < Duration::from_secs(2));

        let missing = Command::new("tlacuache-no-existe");
        assert_eq!(
            run_with_timeout(missing, TIMEOUT, 10),
            Err(ExternalError::Missing)
        );
    }

    #[test]
    fn dash_names_are_passed_as_absolute_paths() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("-v.pdf");
        std::fs::write(&file, "").unwrap();
        for command in [pdf_command(&file), ffprobe_command(&file)] {
            let path_arg = command
                .get_args()
                .find(|a| a.to_string_lossy().ends_with("-v.pdf"))
                .unwrap();
            assert!(Path::new(path_arg).is_absolute());
        }
    }

    #[test]
    fn describes_ffprobe_json() {
        let json = r#"{
            "streams": [
                {"codec_type": "video", "codec_name": "h264", "width": 1920, "height": 1080},
                {"codec_type": "audio", "codec_name": "aac", "channels": 2, "sample_rate": "48000"}
            ],
            "format": {"format_name": "mov,mp4", "format_long_name": "QuickTime / MOV",
                       "duration": "3725.4", "bit_rate": "5200000"}
        }"#;
        let rows = describe_media(json).unwrap();
        let get = |label: &str| {
            rows.iter()
                .find(|(l, _)| l == label)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(get("Duración"), Some("1:02:05"));
        assert_eq!(get("Formato"), Some("QuickTime / MOV"));
        assert_eq!(get("Video"), Some("h264 · 1920×1080"));
        assert_eq!(get("Audio"), Some("aac · 2 canales · 48 kHz"));
        assert_eq!(get("Bitrate"), Some("5200 kb/s"));
        assert_eq!(describe_media("no es json"), None);
    }
}
