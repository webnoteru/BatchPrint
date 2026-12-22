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
#[cfg(not(windows))]
fn direct(p:&Path)->bool{matches!(extension(p).as_str(),"pdf"|"jpg"|"jpeg"|"png"|"bmp"|"tif"|"tiff")}
#[cfg(windows)]
fn native(kind:&str,mode:&str,source:&Path,dest:Option<&Path>,printer:&str,copies:u32)->Result<String,String>{
 let d=tempdir().map_err(|e|e.to_string())?;
 let script=d.path().join("native-print.ps1");
 fs::write(&script,include_bytes!("native-print.ps1")).map_err(|e|e.to_string())?;
 let powershell=env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(||PathBuf::from(r"C:\Windows")).join("System32/WindowsPowerShell/v1.0/powershell.exe");
 let mut c=command(powershell);
 c.args(["-NoLogo","-NoProfile","-NonInteractive","-STA","-ExecutionPolicy","Bypass","-File"]).arg(&script)
 .env("BATCHPRINT_MODE",mode).env("BATCHPRINT_KIND",kind).env("BATCHPRINT_SOURCE",source)
 .env("BATCHPRINT_DEST",dest.unwrap_or_else(||Path::new(""))).env("BATCHPRINT_PRINTER",printer).env("BATCHPRINT_COPIES",copies.to_string());
 run(c,Duration::from_secs(300))
}
#[cfg(windows)]
fn kind(ext:&str)->&'static str{match ext{
 "pdf"=>"pdf","jpg"|"jpeg"|"png"|"bmp"|"tif"|"tiff"=>"image","txt"=>"text",
 "doc"|"docx"|"rtf"|"odt"=>"word",
 "xls"|"xlsx"|"xlsm"|"xlsb"|"xlt"|"xltx"|"xltm"|"ods"|"csv"=>"excel",
 "ppt"|"pptx"|"odp"=>"powerpoint",_=>"unknown"
}}
pub fn preflight(files:&[PathBuf])->Result<(),String>{
 #[cfg(not(windows))] if files.iter().any(|p|!direct(p))&&office().is_none(){return Err("Установите LibreOffice для печати офисных документов.".into());}
 #[cfg(windows)] let _=files; // Resolve optional Office engines per file in worker.
 Ok(())
}
fn convert_lo(path:&Path,folder:&Path)->Result<PathBuf,String>{
 let exe=office().ok_or("Не найден совместимый офисный пакет. Установите Microsoft Office или LibreOffice.")?;
 let profile=folder.join("profile");let url=url::Url::from_directory_path(&profile).map_err(|_|"Не удалось создать URL профиля")?;
 let mut c=command(exe);c.arg(format!("-env:UserInstallation={url}")).args(["--headless","--nologo","--nodefault","--norestore","--convert-to","pdf","--outdir"]).arg(folder).arg(path);
 let output=run(c,Duration::from_secs(180))?;
 let mut name=path.file_stem().ok_or("Некорректное имя файла")?.to_os_string();name.push(".pdf");let result=folder.join(name);
 if !result.is_file()||fs::metadata(&result).map(|m|m.len()).unwrap_or(0)==0{return Err(format!("Не удалось преобразовать в PDF: {output}"));}Ok(result)
}
pub fn print_file(path:&Path,printer:&str,copies:u32)->Result<String,String>{
 let path=path.canonicalize().map_err(|e|format!("Файл недоступен: {e}"))?;
 #[cfg(windows)] let path={let s=path.to_string_lossy();if let Some(rest)=s.strip_prefix(r"\\?\UNC\"){PathBuf::from(format!(r"\\{rest}"))}else if let Some(rest)=s.strip_prefix(r"\\?\"){PathBuf::from(rest)}else{path.clone()}};
 let ext=extension(&path);
 if matches!(ext.as_str(),"xlsx"|"xlsm"|"xlsb"|"xltx"|"xltm"|"docx"|"pptx"){
 use std::io::Read;let mut header=[0u8;4];fs::File::open(&path).and_then(|mut f|f.read_exact(&mut header)).map_err(|e|format!("Некорректный офисный файл: {e}"))?;
 if header!=*b"PK\x03\x04"{return Err("Некорректный или защищённый паролем офисный файл.".into());}}
 let temp=tempdir().map_err(|e|e.to_string())?;
 #[cfg(windows)]{
 let k=kind(&ext);
 if k=="unknown"{return Err("Неподдерживаемый формат".into())}
 let (printable,print_kind)=if matches!(k,"pdf"|"image"|"text"){(path.clone(),k)}else{
 let dest=temp.path().join("office-export.pdf");
 let result=native(k,"export",&path,Some(&dest),"",1)?;
 let pdf=if result.trim()=="UNAVAILABLE"{convert_lo(&path,temp.path())?}
 else if result.trim()=="EXPORTED"&&dest.is_file()&&fs::metadata(&dest).map(|m|m.len()).unwrap_or(0)>0{dest}
 else{return Err(format!("Ошибка экспорта Office: {result}"))};
 (pdf,"pdf")};
 let result=native(print_kind,"print",&printable,None,printer,copies)?;
 if result.trim()!="SUBMITTED"{return Err(format!("Не подтверждена отправка задания: {result}"))}
 Ok("Передано в очередь Windows".into())
 }
 #[cfg(not(windows))]{
 let printable=if direct(&path){path.clone()}else{convert_lo(&path,temp.path())?};
 let mut c=command("lp");c.arg("-d").arg(printer).arg("-n").arg(copies.to_string()).arg("-t").arg(path.file_name().unwrap_or_default()).arg("--").arg(&printable).env("LC_ALL","C");run(c,Duration::from_secs(180))
 }
}

#[cfg(test)] mod tests{use super::*;
 #[test] fn extensions_and_temporary_files(){assert!(supported(Path::new("Документ.DOCX")));assert!(supported(Path::new("Таблица.XLSM")));assert!(supported(Path::new("Таблица.xlsb")));assert!(!supported(Path::new("~$doc.docx")));assert!(!supported(Path::new("script.exe")));}
 #[test] fn virtual_printers(){assert!(is_virtual("Microsoft Print to PDF"));assert!(!is_virtual("HP LaserJet"));}
}

#[cfg(all(test,windows))]
mod native_tests{
 use super::*;
 fn fixture_pdf()->Vec<u8>{
  let mut out=b"%PDF-1.4\n".to_vec();
  let stream="0 0 0 rg\n20 20 100 100 re f\n";
  let objects=vec![
   "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
   "<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>".to_string(),
   "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Resources << >> /Contents 4 0 R >>".to_string(),
   format!("<< /Length {} >>\nstream\n{}endstream",stream.len(),stream),
   "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Resources << >> /Contents 4 0 R >>".to_string()
  ];
  let mut offsets=vec![];
  for (i,obj) in objects.iter().enumerate(){offsets.push(out.len());out.extend(format!("{} 0 obj\n{}\nendobj\n",i+1,obj).as_bytes());}
  let xref=out.len();out.extend(format!("xref\n0 {}\n0000000000 65535 f \n",offsets.len()+1).as_bytes());
  for off in offsets{out.extend(format!("{off:010} 00000 n \n").as_bytes());}
  out.extend(format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes());out
 }
 #[test]fn native_pdf_two_pages(){let d=tempdir().unwrap();let p=d.path().join("Тест [PDF].pdf");fs::write(&p,fixture_pdf()).unwrap();assert_eq!(native("pdf","render-test",&p,None,"",1).unwrap(),"RENDERED 2");}
 #[test]fn native_image(){let d=tempdir().unwrap();let p=d.path().join("Изображение.bmp");let mut b=vec![0u8;58];b[0..2].copy_from_slice(b"BM");b[2..6].copy_from_slice(&58u32.to_le_bytes());b[10..14].copy_from_slice(&54u32.to_le_bytes());b[14..18].copy_from_slice(&40u32.to_le_bytes());b[18..22].copy_from_slice(&1u32.to_le_bytes());b[22..26].copy_from_slice(&1u32.to_le_bytes());b[26..28].copy_from_slice(&1u16.to_le_bytes());b[28..30].copy_from_slice(&24u16.to_le_bytes());fs::write(&p,b).unwrap();assert_eq!(native("image","render-test",&p,None,"",1).unwrap(),"RENDERED 1");}
 #[test]fn native_text_multiple_pages(){let d=tempdir().unwrap();let p=d.path().join("Текст.txt");fs::write(&p,"Строка для проверки печати.\n".repeat(300)).unwrap();let r=native("text","render-test",&p,None,"",1).unwrap();let n:u32=r.strip_prefix("RENDERED ").unwrap().parse().unwrap();assert!(n>1);}
 #[test]fn native_invalid_pdf(){let d=tempdir().unwrap();let p=d.path().join("broken.pdf");fs::write(&p,b"bad pdf").unwrap();assert!(native("pdf","render-test",&p,None,"",1).is_err());}
 #[test]fn optional_office_detection(){for k in ["word","excel","powerpoint"]{let r=native(k,"detect",Path::new(""),None,"",1).unwrap();assert!(matches!(r.as_str(),"AVAILABLE"|"UNAVAILABLE"));}}
 #[test]fn no_third_party_required_for_native_formats(){assert!(preflight(&[PathBuf::from("a.pdf"),PathBuf::from("b.jpg"),PathBuf::from("c.txt")]).is_ok());}
}
