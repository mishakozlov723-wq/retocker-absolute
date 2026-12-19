// Optional local PCM recognizer. All URLs and hashes are fixed by the signed Voice build.
use crate::{sys, upd};
use sha2::{Digest, Sha256};
use std::{
  io::{BufRead, BufReader, Read, Write},
  os::windows::process::CommandExt,
  path::PathBuf,
  process::{Child, Command, Stdio},
  sync::Mutex,
  thread,
};
use tauri::{AppHandle, Emitter};

const BASE:&str="https://raw.githubusercontent.com/dkaraush/tinyasr/27a9038d667b49350b529dfcadb45c210f98be75/models/";
const CLI:&str="https://github.com/mishakozlov723-wq/retocker-absolute/releases/download/tiny-stream-v1/tiny-stream.exe";
const FILES: [(&str, usize, &str); 3] = [
  (
    "tiny-stream.exe",
    1052160,
    "c7dc433893ed2bc9cec4f13eb4c08527b7c63ded8b33cd8de7225c3b493aa59f",
  ),
  (
    "silero_vad.onnx",
    2204103,
    "f6f4407b41e05e277e7f5cfd9b9ae957b1dfe763c6076a934734c0b448e09b31",
  ),
  (
    "en-ru-uk.tzf",
    38257705,
    "78ab8bfdf294829dcc804ec9403283bb9ce4e69483ea59812c49ea5934b7ee69",
  ),
];
fn dir() -> PathBuf {
  sys::local_appdata()
    .join("com.retocker.absolute")
    .join("tiny-v1")
}
fn valid(data: &[u8], size: usize, hash: &str) -> bool {
  data.len() == size && format!("{:x}", Sha256::digest(data)) == hash
}
fn installed() -> bool {
  FILES
    .iter()
    .all(|(name, size, hash)| std::fs::read(dir().join(name)).is_ok_and(|d| valid(&d, *size, hash)))
}
static DOWNLOAD: Mutex<()> = Mutex::new(());
#[tauri::command]
pub async fn tiny_status() -> bool {
  tauri::async_runtime::spawn_blocking(installed)
    .await
    .unwrap_or(false)
}
#[tauri::command]
pub async fn tiny_get(app: AppHandle) -> Result<(), String> {
  tauri::async_runtime::spawn_blocking(move || {
    let _lock = DOWNLOAD.try_lock().map_err(|_| "Загрузка уже идёт")?;
    download(&dir(), |bytes| {
      let _ = app.emit("tiny_dl", bytes);
    })
  })
  .await
  .map_err(|e| e.to_string())?
}
fn download(root: &std::path::Path, mut progress: impl FnMut(u64)) -> Result<(), String> {
  std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
  let mut done = 0;
  for (name, size, hash) in FILES {
    let path = root.join(name);
    let exe = name.ends_with(".exe");
    let url = if exe {
      CLI.to_string()
    } else {
      format!("{BASE}{name}.gz")
    };
    if !std::fs::read(&path).is_ok_and(|d| valid(&d, size, hash)) {
      let mut last = 0;
      let mut data = upd::fetch(&url, &mut |n, _| {
        if n >= last + 262144 {
          last = n;
          progress(done + n);
        }
      })?;
      if !exe {
        let mut decoded = Vec::new();
        flate2::read::GzDecoder::new(&data[..])
          .take(size as u64 + 1)
          .read_to_end(&mut decoded)
          .map_err(|_| "Ошибка распаковки")?;
        data = decoded;
      }
      if !valid(&data, size, hash) {
        return Err(format!("Ошибка проверки {name}"));
      }
      let tmp = root.join("download.part");
      std::fs::write(&tmp, data)
        .and_then(|_| std::fs::rename(tmp, path))
        .map_err(|e| e.to_string())?;
    }
    done += match name {
      "tiny-stream.exe" => 1052160,
      "silero_vad.onnx" => 1936861,
      _ => 33400935,
    };
  }
  Ok(())
}
struct Stream {
  id: u32,
  child: Child,
  reader: thread::JoinHandle<Option<String>>,
}
static ACTIVE: Mutex<Option<Stream>> = Mutex::new(None);
fn stop(mut s: Stream) {
  let _ = s.child.kill();
  let _ = s.child.wait();
}
#[tauri::command]
pub async fn tiny_start(app: AppHandle, id: u32, lang: String, fast: bool) -> Result<(), String> {
  tauri::async_runtime::spawn_blocking(move || {
    let mut slot = ACTIVE.lock().unwrap();
    if let Some(old) = slot.take() {
      stop(old);
    }
    let languages = match lang.as_str() {
      "auto" => "ru,en,uk",
      "en" => "en",
      "uk" => "uk",
      _ => "ru",
    };
    let root = dir();
    if !installed() {
      return Err("Проверь загрузку TinyASR".into());
    }
    *slot = Some(launch(&root, id, languages, fast, move |text| {
      let _ = app.emit("tiny_text", serde_json::json!({"id":id,"text":text}));
    })?);
    Ok(())
  })
  .await
  .map_err(|e| e.to_string())?
}
fn launch(
  root: &std::path::Path,
  id: u32,
  languages: &str,
  fast: bool,
  mut emit: impl FnMut(&str) + Send + 'static,
) -> Result<Stream, String> {
  let mut child = Command::new(root.join(FILES[0].0))
    .arg(root.join(FILES[2].0))
    .arg(root.join(FILES[1].0))
    .arg(languages)
    .arg(if fast { "fast" } else { "normal" })
    .creation_flags(0x08000000)
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .spawn()
    .map_err(|e| e.to_string())?;
  let output = child.stdout.take().unwrap();
  let reader = thread::spawn(move || {
    for line in BufReader::new(output).lines().map_while(Result::ok) {
      if let Some(text) = line.strip_prefix("F ") {
        return Some(text.into());
      }
      if let Some(text) = line.strip_prefix("P ") {
        emit(text);
      }
    }
    None
  });
  Ok(Stream { id, child, reader })
}
#[tauri::command]
pub async fn tiny_feed(request: tauri::ipc::Request<'_>) -> Result<(), String> {
  let tauri::ipc::InvokeBody::Raw(b) = request.body() else {
    return Err("PCM".into());
  };
  if b.len() <= 4 || b.len() > 3204 || b.len() % 2 != 0 {
    return Err("PCM".into());
  }
  let id = u32::from_le_bytes(b[..4].try_into().unwrap());
  let audio = b[4..].to_vec();
  tauri::async_runtime::spawn_blocking(move || {
    let mut slot = ACTIVE.lock().unwrap();
    let s = slot
      .as_mut()
      .filter(|s| s.id == id)
      .ok_or("Сеанс завершён")?;
    s.child
      .stdin
      .as_mut()
      .unwrap()
      .write_all(&audio)
      .map_err(|e| e.to_string())
  })
  .await
  .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn tiny_finish(id: u32, cancel: bool) -> Result<String, String> {
  tauri::async_runtime::spawn_blocking(move || {
    let mut s = {
      let mut slot = ACTIVE.lock().unwrap();
      if slot.as_ref().map(|s| s.id) != Some(id) {
        return Err("Сеанс завершён".into());
      }
      slot.take().unwrap()
    };
    if cancel {
      stop(s);
      return Ok(String::new());
    }
    drop(s.child.stdin.take());
    if !s.child.wait().is_ok_and(|status| status.success()) {
      return Err("Ошибка TinyASR".into());
    }
    s.reader
      .join()
      .ok()
      .flatten()
      .ok_or_else(|| "Нет ответа TinyASR".to_string())
  })
  .await
  .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
  use super::*;
  #[test]
  #[ignore = "downloads the optional runtime and requires TINY_PCM (16 kHz signed 16-bit mono)"]
  fn local_dictation() {
    let root = std::env::current_dir().unwrap().join("target/tiny-test");
    download(&root, |_| {}).unwrap();
    let data = std::fs::read(std::env::var("TINY_PCM").unwrap()).unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    let mut s = launch(&root, 1, "ru", false, move |t| {
      let _ = tx.send(t.to_owned());
    })
    .unwrap();
    for chunk in data.chunks(3200) {
      s.child.stdin.as_mut().unwrap().write_all(chunk).unwrap();
    }
    *ACTIVE.lock().unwrap() = Some(s);
    let text = tauri::async_runtime::block_on(tiny_finish(1, false)).unwrap();
    assert!(!text.is_empty() && rx.try_iter().any(|t| !t.is_empty()));
    println!("{text}");
  }
}
