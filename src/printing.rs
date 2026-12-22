use std::{env, fs, path::{Path, PathBuf}, process::{Command, Stdio}, thread, time::{Duration, Instant}};
use tempfile::tempdir;
pub const FORMATS: &[&str] = &["pdf","doc","docx","odt","rtf","txt","xls","xlsx","xlsm","xlsb","xlt","xltx","xltm","ods","csv","ppt","pptx","odp","jpg","jpeg","png","bmp","tif","tiff"];
pub fn extension(p:&Path)->String{p.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase()}
pub fn supported(p:&Path)->bool{FORMATS.contains(&extension(p).as_str())&&!p.file_name().unwrap_or_default().to_string_lossy().starts_with("~$")}
fn command(program:impl AsRef<std::ffi::OsStr>)->Command{
 let mut c=Command::new(program);
 #[cfg(windows)] {use std::os::windows::process::CommandExt;c.creation_flags(0x08000000);}
 c.stdin(Stdio::null());c
}
fn run(mut cmd:Command,timeout:Duration)->Result<String,String>{
 let d=tempdir().map_err(|e|e.to_string())?;
 let out=d.path().join("stdout");let err=d.path().join("stderr");
 cmd.stdout(Stdio::from(fs::File::create(&out).map_err(|e|e.to_string())?));
 cmd.stderr(Stdio::from(fs::File::create(&err).map_err(|e|e.to_string())?));
 let mut child=cmd.spawn().map_err(|e|format!("Не удалось запустить {:?}: {e}",cmd.get_program()))?;
 let start=Instant::now();
 loop{match child.try_wait(){
 Ok(Some(s))=>{let stdout=String::from_utf8_lossy(&fs::read(&out).unwrap_or_default()).trim().to_owned();let stderr=String::from_utf8_lossy(&fs::read(&err).unwrap_or_default()).trim().to_owned();return if s.success(){Ok(stdout)}else{Err(format!("Код {s}: {stderr} {stdout}"))};},
 Ok(None) if start.elapsed()<timeout=>thread::sleep(Duration::from_millis(100)),
 Ok(None)=>{let _=child.kill();let _=child.wait();return Err("Превышено время ожидания. Проверьте очередь принтера перед повтором.".into());},
 Err(e)=>{let _=child.kill();let _=child.wait();return Err(e.to_string());}
 }}
}
fn locate(var:&str,candidates:Vec<PathBuf>,names:&[&str])->Option<PathBuf>{
 if let Some(p)=env::var_os(var).map(PathBuf::from).filter(|p|p.is_file()){return Some(p);}
 for p in candidates{if p.is_file(){return Some(p);}}
 if let Some(path)=env::var_os("PATH"){for dir in env::split_paths(&path){for name in names{let p=dir.join(name);if p.is_file(){return Some(p);}}}}
 None
}
pub fn office()->Option<PathBuf>{
 let mut paths=Vec::new();
 #[cfg(windows)] for root in ["ProgramFiles","ProgramFiles(x86)"]{if let Some(p)=env::var_os(root){paths.push(PathBuf::from(p).join("LibreOffice/program/soffice.com"));}}
 #[cfg(target_os="macos")] {paths.push(PathBuf::from("/Applications/LibreOffice.app/Contents/MacOS/soffice"));if let Some(home)=env::var_os("HOME"){paths.push(PathBuf::from(home).join("Applications/LibreOffice.app/Contents/MacOS/soffice"));}}
 #[cfg(all(unix,not(target_os="macos")))] paths.push(PathBuf::from("/usr/bin/soffice"));
 locate("BATCHPRINT_OFFICE",paths,&["soffice.com","soffice","libreoffice"])
}
#[cfg(windows)]
pub fn sumatra()->Option<PathBuf>{
 let mut paths=Vec::new();
 for root in ["ProgramFiles","ProgramFiles(x86)","LOCALAPPDATA"]{if let Some(p)=env::var_os(root){paths.push(PathBuf::from(p).join("SumatraPDF/SumatraPDF.exe"));}}
 if let Ok(exe)=env::current_exe(){if let Some(d)=exe.parent(){paths.push(d.join("SumatraPDF.exe"));}}
 locate("BATCHPRINT_SUMATRA",paths,&["SumatraPDF.exe"])
}
pub fn printers()->Result<Vec<String>,String>{
 #[cfg(windows)] let mut list:Vec<String>={
 let mut c=command("powershell.exe");
 c.args(["-NoProfile","-NonInteractive","-Command","[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); $ErrorActionPreference='Stop'; ConvertTo-Json -Compress -InputObject @(Get-CimInstance Win32_Printer | Select-Object -ExpandProperty Name)"]);
 let raw=run(c,Duration::from_secs(25))?;
 serde_json::from_str::<Vec<String>>(raw.trim_start_matches('\u{feff}')).map_err(|e|format!("Ошибка списка принтеров: {e}"))?};
 #[cfg(not(windows))] let mut list:Vec<String>={let mut c=command("lpstat");c.arg("-a").env("LC_ALL","C");run(c,Duration::from_secs(15))?.lines().filter_map(|line|line.split_whitespace().next().map(str::to_owned)).collect()};
 list.sort();list.dedup();Ok(list)
}
pub fn is_virtual(name:&str)->bool{let n=name.to_lowercase();["pdf","xps","onenote","fax","факс"].iter().any(|s|n.contains(s))}
fn direct(p:&Path)->bool{matches!(extension(p).as_str(),"pdf"|"jpg"|"jpeg"|"png"|"bmp"|"tif"|"tiff")}
pub fn preflight(files:&[PathBuf])->Result<(),String>{
 if files.iter().any(|p|!direct(p))&&office().is_none(){return Err("Установите LibreOffice для печати офисных документов.".into());}
 #[cfg(windows)] if sumatra().is_none(){return Err("Установите SumatraPDF для печати PDF и изображений.".into());}
 Ok(())
}
pub fn print_file(path:&Path,printer:&str,copies:u32)->Result<String,String>{
 let path=path.canonicalize().map_err(|e|format!("Файл недоступен: {e}"))?;
 #[cfg(windows)] let path={let s=path.to_string_lossy();if let Some(rest)=s.strip_prefix(r"\\?\UNC\"){PathBuf::from(format!(r"\\{rest}"))}else if let Some(rest)=s.strip_prefix(r"\\?\"){PathBuf::from(rest)}else{path.clone()}};
 let ext=extension(&path);
 if matches!(ext.as_str(),"xlsx"|"xlsm"|"xlsb"|"xltx"|"xltm"|"docx"|"pptx"){
 use std::io::Read;let mut header=[0u8;4];fs::File::open(&path).and_then(|mut f|f.read_exact(&mut header)).map_err(|e|format!("Некорректный офисный файл: {e}"))?;
 if header!=*b"PK\x03\x04"{return Err("Некорректный или защищённый паролем офисный файл.".into());}}
 let temp=tempdir().map_err(|e|e.to_string())?;
 let printable=if direct(&path){path.clone()}else{
 let exe=office().ok_or("LibreOffice не найден")?;
 let profile=temp.path().join("profile");let url=url::Url::from_directory_path(&profile).map_err(|_|"Не удалось создать URL профиля")?;
 let mut c=command(exe);c.arg(format!("-env:UserInstallation={url}")).args(["--headless","--nologo","--nodefault","--norestore","--convert-to","pdf","--outdir"]).arg(temp.path()).arg(&path);
 let output=run(c,Duration::from_secs(180))?;
 let mut name=path.file_stem().ok_or("Некорректное имя файла")?.to_os_string();name.push(".pdf");let result=temp.path().join(name);
 if !result.is_file()||fs::metadata(&result).map(|m|m.len()).unwrap_or(0)==0{return Err(format!("Не удалось преобразовать в PDF: {output}"));}result};
 #[cfg(windows)] {let exe=sumatra().ok_or("SumatraPDF не найден")?;let mut c=command(exe);c.arg("-print-to").arg(printer).arg("-silent").arg("-print-settings").arg(format!("{copies}x")).arg(&printable);run(c,Duration::from_secs(180))?;Ok("Передано в очередь Windows".into())}
 #[cfg(not(windows))] {let mut c=command("lp");c.arg("-d").arg(printer).arg("-n").arg(copies.to_string()).arg("-t").arg(path.file_name().unwrap_or_default()).arg("--").arg(&printable).env("LC_ALL","C");run(c,Duration::from_secs(180))}
}
#[cfg(test)] mod tests{use super::*;
 #[test] fn extensions_and_temporary_files(){assert!(supported(Path::new("Документ.DOCX")));assert!(supported(Path::new("Таблица.XLSM")));assert!(supported(Path::new("Таблица.xlsb")));assert!(!supported(Path::new("~$doc.docx")));assert!(!supported(Path::new("script.exe")));}
 #[test] fn virtual_printers(){assert!(is_virtual("Microsoft Print to PDF"));assert!(!is_virtual("HP LaserJet"));}
}
