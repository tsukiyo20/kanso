//! Page-scoped macOS speech. Text travels over stdin, never command arguments.
use std::io::{self, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

pub fn read_page(text: String, stop: Receiver<()>) -> io::Result<()> {
    speak(Command::new("/usr/bin/say"), text, stop)
}

fn speak(mut command: Command, text: String, stop: Receiver<()>) -> io::Result<()> {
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
                Ok(())
            } else {
                Err(io::Error::other(status.to_string()))
            };
        }
        if !matches!(
            stop.recv_timeout(Duration::from_millis(80)),
            Err(RecvTimeoutError::Timeout)
        ) {
            let _ = child.kill();
            child.wait()?;
            return Ok(());
        }
    }
}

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
    let result = speak(command, "A quiet page.".into(), rx);
    let size = std::fs::metadata(path).map(|info| info.len());
    std::fs::remove_dir_all(dir).unwrap();
    result.unwrap();
    assert!(size.unwrap() > 1024);
}
