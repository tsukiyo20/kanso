//! Cross-platform native speech (macOS / Windows / Linux) with UTF-16
//! sentence splitting for live highlight tracking. Text travels over stdin,
//! never command arguments.

use std::io::{self, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

/// Splits `text` into speakable sentences with exact UTF-16 `(start, end)`
/// offsets shifted by `base_offset`.
pub fn split_sentences_utf16(text: &str, base_offset: u32) -> Vec<(u32, u32, String)> {
    let mut out = Vec::new();
    let mut seg_start_u16 = base_offset;
    let mut seg_end_u16 = base_offset;
    let mut seg = String::new();
    let mut cursor_u16 = base_offset;

    for ch in text.chars() {
        let len = ch.len_utf16() as u32;
        if seg.is_empty() && ch.is_whitespace() {
            cursor_u16 += len;
            continue;
        }
        if seg.is_empty() {
            seg_start_u16 = cursor_u16;
        }
        seg.push(ch);
        cursor_u16 += len;
        seg_end_u16 = cursor_u16;

        let is_break = matches!(ch, '\n' | '。' | '！' | '？' | '.' | '!' | '?');
        if is_break {
            let trimmed = seg.trim();
            if !trimmed.is_empty() {
                out.push((seg_start_u16, seg_end_u16, trimmed.to_owned()));
            }
            seg.clear();
        }
    }
    let trimmed = seg.trim();
    if !trimmed.is_empty() {
        out.push((seg_start_u16, seg_end_u16, trimmed.to_owned()));
    }
    out
}

/// Speaks one sentence using the host OS's native speech command.
/// Returns `Ok(true)` if finished naturally, or `Ok(false)` if interrupted via `stop`.
pub fn read_sentence(text: String, stop: &Receiver<()>) -> io::Result<bool> {
    let command = platform_command()?;
    speak(command, text, stop)
}

#[cfg(target_os = "macos")]
fn platform_command() -> io::Result<Command> {
    Ok(Command::new("/usr/bin/say"))
}

#[cfg(target_os = "windows")]
fn platform_command() -> io::Result<Command> {
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "Add-Type -AssemblyName System.Speech; $s = New-Object System.Speech.Synthesis.SpeechSynthesizer; $s.Speak([Console]::In.ReadToEnd())",
    ]);
    Ok(cmd)
}

#[cfg(target_os = "linux")]
fn platform_command() -> io::Result<Command> {
    if Command::new("spd-say").arg("--version").output().is_ok() {
        let mut cmd = Command::new("spd-say");
        cmd.arg("-w").arg("-e");
        return Ok(cmd);
    }
    let mut cmd = Command::new("espeak-ng");
    cmd.arg("--stdin");
    Ok(cmd)
}

fn speak(mut command: Command, text: String, stop: &Receiver<()>) -> io::Result<bool> {
    let mut child = command.stdin(Stdio::piped()).spawn()?;
    let result = child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(text.as_bytes());
    if let Err(e) = result {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    loop {
        if let Some(status) = child.try_wait()? {
            return if status.success() {
                Ok(true)
            } else {
                Err(io::Error::other(status.to_string()))
            };
        }
        if !matches!(
            stop.recv_timeout(Duration::from_millis(60)),
            Err(RecvTimeoutError::Timeout)
        ) {
            let _ = child.kill();
            child.wait()?;
            return Ok(false);
        }
    }
}

#[test]
fn splits_sentences_with_exact_utf16_offsets() {
    let sample = "第一句。Second sentence!\n第三句";
    let parts = split_sentences_utf16(sample, 10);
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0], (10, 14, "第一句。".into()));
    assert_eq!(parts[1].2, "Second sentence!");
    assert_eq!(parts[2].2, "第三句");
}

#[cfg(target_os = "macos")]
#[test]
fn speech_outputs_audio_to_a_file_without_playback() {
    let dir = std::env::temp_dir().join(format!(
        "kanso-speech-{}-{}",
        std::process::id(),
        kanso_core::now_ms()
    ));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("page.aiff");
    let mut command = Command::new("/usr/bin/say");
    command.arg("-o").arg(&path);
    let (_tx, rx) = std::sync::mpsc::channel();
    let result = speak(command, "A quiet page.".into(), &rx);
    let size = std::fs::metadata(path).map(|info| info.len());
    std::fs::remove_dir_all(dir).unwrap();
    assert!(result.unwrap());
    assert!(size.unwrap() > 1024);
}
