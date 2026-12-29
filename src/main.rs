#![windows_subsystem = "windows"]
//! CrotCut. Tanpa argumen: membuka editor. Dengan argumen: beberapa perintah baris perintah.
use crotcut::export::{Codec, Engine, Progress, Settings, recommended_kbps};
use crotcut::{media, store};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;

const HELP: &str = "CrotCut - editor video

Pemakaian:
  crotcut [FILE...]                    buka editor, impor FILE bila ada
  crotcut info FILE                    tampilkan info media (JSON)
  crotcut encoder                      daftar encoder yang berfungsi di komputer ini
  crotcut ekspor PROYEK HASIL.mp4 [opsi]
      --ukuran 720|1080|1440|2160     sisi pendek (bawaan 1080)
      --fps 24|30|60                  (bawaan: fps proyek)
      --hevc                          pakai HEVC, bukan H.264
      --bitrate KBPS                  (bawaan: sesuai ukuran)
      --mesin nvenc|amf|cpu           (bawaan: otomatis)
  crotcut hapus-kunci                  hapus semua API key dan login Google CrotCut dari komputer ini
  crotcut --help | --version
";

fn cli(a: &[String]) -> anyhow::Result<()> {
    let val = |k: &str| a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).cloned();
    match a[0].as_str() {
        "--help" | "-h" => print!("{HELP}"),
        "--version" | "-V" => println!("crotcut {}", env!("CARGO_PKG_VERSION")),
        "info" => {
            let f = a.get(1).ok_or_else(|| anyhow::anyhow!("Sebutkan nama file"))?;
            println!("{}", serde_json::to_string_pretty(&media::probe(f.as_ref())?)?);
        }
        "encoder" => {
            for c in [Codec::H264, Codec::Hevc] {
                let v: Vec<_> = crotcut::export::engines(c).into_iter().map(Engine::label).collect();
                println!("{c:?}: {}", v.join(", "));
            }
        }
        "hapus-kunci" => {
            for p in crotcut::llm::Provider::ALL {
                crotcut::secrets::delete(p.id())?;
            }
            crotcut::akun::Account::new().forget()?;
            println!("Semua API key dan login Google CrotCut dihapus dari Windows Credential Manager");
        }
        "ekspor" => {
            let (Some(p), Some(o)) = (a.get(1), a.get(2)) else { anyhow::bail!("Sebutkan file proyek dan file hasil") };
            let p = store::load_file(p.as_ref())?;
            let num = |k: &str, d: u32| val(k).map_or(Ok(d), |v| v.parse().map_err(|_| anyhow::anyhow!("Nilai {k} tidak valid: {v}")));
            let short = num("--ukuran", 1080)?;
            anyhow::ensure!(crotcut::export::SIZES.iter().any(|s| s.0 == short), "Ukuran harus 480, 720, 1080, 1440, 2160, atau 4320");
            let fps = num("--fps", p.fps)?;
            anyhow::ensure!(crotcut::model::FPS.contains(&fps), "FPS harus 24, 25, 30, 50, atau 60");
            let codec = if a.iter().any(|x| x == "--hevc") { Codec::Hevc } else { Codec::H264 };
            let engine = match val("--mesin").as_deref() {
                None => None,
                Some("nvenc") => Some(Engine::Nvenc),
                Some("amf") => Some(Engine::Amf),
                Some("cpu") => Some(Engine::Cpu),
                Some(x) => anyhow::bail!("Mesin tidak dikenal: {x}"),
            };
            let s = Settings { path: std::path::absolute(o)?, short, fps, codec, video_kbps: num("--bitrate", recommended_kbps(short, fps, codec))?, audio_kbps: 256, engine };
            let lib = media::Library::new(store::cache_dir())?;
            let pr = Arc::new(Progress::default());
            let q = pr.clone();
            std::thread::spawn(move || {
                let mut last = 0;
                loop {
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    let n = (q.fraction() * 100.0) as u32;
                    if n >= last + 10 {
                        last = n / 10 * 10;
                        eprintln!("{last}% ({} frame)", q.done.load(Relaxed));
                    }
                }
            });
            let r = crotcut::export::run(&p, &lib, &s, &pr)?;
            println!("Selesai: {} ({}x{}, {} frame, {}, {:.1} detik)", r.path.display(), r.size.0, r.size.1, r.frames, r.engine.label(), r.seconds);
            for n in r.notes {
                eprintln!("{n}");
            }
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn main() -> ExitCode {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let is_cli = a.first().is_some_and(|x| ["--help", "-h", "--version", "-V", "info", "encoder", "ekspor", "hapus-kunci"].contains(&x.as_str()));
    if is_cli {
        // Program jendela tidak punya konsol; tumpangi konsol pemanggil bila ada.
        #[cfg(windows)]
        unsafe {
            let _ = windows::Win32::System::Console::AttachConsole(windows::Win32::System::Console::ATTACH_PARENT_PROCESS);
        }
        return match cli(&a) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("Galat: {e:#}");
                ExitCode::FAILURE
            }
        };
    }
    if let Some(x) = a.iter().find(|x| x.starts_with('-')) {
        eprintln!("Opsi tidak dikenal: {x}\n\n{HELP}");
        return ExitCode::from(2);
    }
    let o = crotcut::ui::Options { open: a.into_iter().map(PathBuf::from).collect(), ..Default::default() };
    match crotcut::ui::launch(o) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            #[cfg(windows)]
            rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("CrotCut").set_description(format!("CrotCut tidak bisa dibuka.\n{e}")).show();
            eprintln!("Galat: {e}");
            ExitCode::FAILURE
        }
    }
}
