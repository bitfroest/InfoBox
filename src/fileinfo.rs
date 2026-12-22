use md5::{Digest, Md5};
use std::ffi::c_void;
use std::fs::File;
use std::io::Read;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

#[derive(Clone, Default)]
pub struct Entry {
    pub name: String,
    pub full_name: String,
    pub file_version: String,
    pub product_version: String,
    pub size: u64,
    pub md5: String,
    pub modified: String,
}

impl Entry {
    pub fn size_text(&self) -> String {
        if self.full_name.is_empty() {
            String::new()
        } else {
            format!("{} Bytes", format_thousands(self.size))
        }
    }
}

/// Formatiert eine Zahl mit Punkt als Tausendertrenner (deutsch).
pub fn format_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

fn is_target(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("dll"))
        .unwrap_or(false)
}

/// Einzeldateien werden unverändert übernommen, Ordner rekursiv nach EXE/DLL durchsucht.
pub fn collect_files(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for p in paths {
        if p.is_dir() {
            out.extend(
                WalkDir::new(p)
                    .into_iter()
                    .filter_map(Result::ok)
                    .filter(|e| e.file_type().is_file() && is_target(e.path()))
                    .map(|e| e.into_path()),
            );
        } else if p.is_file() {
            out.push(p.clone());
        }
    }
    out.sort();
    out.dedup();
    out
}

fn md5_of(path: &Path) -> std::io::Result<String> {
    let mut f = File::open(path)?;
    let mut hasher = Md5::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect())
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Liest einen String-Wert aus dem Versions-Block (leer, wenn nicht vorhanden).
fn query_string(block: &[u8], sub_block: &str) -> Option<String> {
    let name = wide(sub_block);
    let mut ptr: *mut c_void = std::ptr::null_mut();
    let mut len: u32 = 0;
    // SAFETY: `block` stammt von GetFileVersionInfoW und bleibt während des Aufrufs gültig;
    // `name` ist nullterminiert. Der zurückgegebene Zeiger zeigt in `block`.
    let ok = unsafe { VerQueryValueW(block.as_ptr().cast(), name.as_ptr(), &mut ptr, &mut len) };
    if ok == 0 || ptr.is_null() || len == 0 {
        return None;
    }
    // SAFETY: VerQueryValueW liefert `len` UTF-16-Zeichen ab `ptr` innerhalb von `block`.
    let slice = unsafe { std::slice::from_raw_parts(ptr as *const u16, len as usize) };
    let text = String::from_utf16_lossy(slice);
    let text = text.trim_end_matches('\0').trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// Liefert (FileVersion, ProductVersion); "0" wenn nichts hinterlegt ist.
fn version_strings(path: &Path) -> (String, String) {
    let w: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let fallback = || ("0".to_owned(), "0".to_owned());
    // SAFETY: `w` ist ein nullterminierter UTF-16-Pfad.
    let size = unsafe { GetFileVersionInfoSizeW(w.as_ptr(), std::ptr::null_mut()) };
    if size == 0 {
        return fallback();
    }
    let mut block = vec![0u8; size as usize];
    // SAFETY: `block` hat genau `size` Bytes.
    let ok = unsafe { GetFileVersionInfoW(w.as_ptr(), 0, size, block.as_mut_ptr().cast()) };
    if ok == 0 {
        return fallback();
    }

    // Sprach-/Codepage-Paare ermitteln, Fallback auf US-Englisch/Unicode.
    let mut langs: Vec<String> = Vec::new();
    let name = wide("\\VarFileInfo\\Translation");
    let mut ptr: *mut c_void = std::ptr::null_mut();
    let mut len: u32 = 0;
    // SAFETY: siehe query_string.
    let found = unsafe { VerQueryValueW(block.as_ptr().cast(), name.as_ptr(), &mut ptr, &mut len) };
    if found != 0 && !ptr.is_null() {
        let pairs = len as usize / 4;
        for i in 0..pairs {
            // SAFETY: Translation-Array besteht aus `pairs` Einträgen à 2×u16; unaligned gelesen.
            let (lang, cp) = unsafe {
                let p = (ptr as *const u16).add(i * 2);
                (p.read_unaligned(), p.add(1).read_unaligned())
            };
            langs.push(format!("{lang:04x}{cp:04x}"));
        }
    }
    langs.push("040904b0".into());
    langs.push("040904e4".into());

    let get = |field: &str| {
        langs
            .iter()
            .find_map(|l| query_string(&block, &format!("\\StringFileInfo\\{l}\\{field}")))
            .unwrap_or_else(|| "0".to_owned())
    };
    (get("FileVersion"), get("ProductVersion"))
}

pub fn read_entry(path: &Path) -> std::io::Result<Entry> {
    let meta = std::fs::metadata(path)?;
    let md5 = md5_of(path).unwrap_or_else(|_| "(nicht lesbar)".into());
    let (file_version, product_version) = version_strings(path);
    let modified = meta
        .modified()
        .map(|t| {
            chrono::DateTime::<chrono::Local>::from(t)
                .format("%d.%m.%Y - %H:%M")
                .to_string()
        })
        .unwrap_or_default();
    Ok(Entry {
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        full_name: path.display().to_string(),
        file_version,
        product_version,
        size: meta.len(),
        md5,
        modified,
    })
}
