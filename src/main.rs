#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod printing;
use eframe::egui::{self,Color32,RichText};
use std::{path::PathBuf,sync::{Arc,atomic::{AtomicBool,Ordering},mpsc},thread,time::Duration};
const PAGE_SIZE:usize=10;
fn page_count(n:usize)->usize{n.div_ceil(PAGE_SIZE).max(1)}
fn page_bounds(n:usize,p:usize)->(usize,usize){let a=p.min(page_count(n)-1)*PAGE_SIZE;(a,(a+PAGE_SIZE).min(n))}
#[derive(Clone,Copy,PartialEq,Eq)]
enum Status{Ready,Waiting,Sending,Sent,Error,Cancelled}
impl Status{
 fn text(self)->&'static str{match self{Self::Ready=>"Готов",Self::Waiting=>"В очереди",Self::Sending=>"Обработка",Self::Sent=>"Отправлен",Self::Error=>"Ошибка",Self::Cancelled=>"Отменён"}}
 fn color(self)->Color32{match self{Self::Sent=>Color32::from_rgb(25,125,83),Self::Error=>Color32::from_rgb(185,55,50),Self::Sending=>Color32::from_rgb(30,95,190),_=>Color32::from_gray(110)}}
}
struct Entry{path:PathBuf,selected:bool,status:Status,detail:String}
enum Event{Printers(Result<Vec<String>,String>),Scan(PathBuf,Vec<PathBuf>,usize,usize),Status(usize,Status,String),Finished}
fn scan_files(folder:&std::path::Path,recursive:bool)->(Vec<PathBuf>,usize,usize){
 let(mut files,mut skipped,mut errors)=(vec![],0,0);
 for item in walkdir::WalkDir::new(folder).follow_links(false).min_depth(1).max_depth(if recursive{usize::MAX}else{1}){
 match item{Ok(e) if e.file_type().is_file()=>{if printing::supported(e.path()){files.push(e.into_path())}else{skipped+=1}},Ok(_)=>{},Err(_)=>errors+=1}
 }
 files.sort_by(|a,b|a.to_string_lossy().to_lowercase().cmp(&b.to_string_lossy().to_lowercase()).then_with(||a.cmp(b)));
 (files,skipped,errors)
}
struct App{
 folder:Option<PathBuf>,entries:Vec<Entry>,page:usize,recursive:bool,printers:Vec<String>,printer:Option<String>,copies:u32,
 busy:bool,scanning:bool,refreshing:bool,stop_on_error:bool,stop:Arc<AtomicBool>,pause:Arc<AtomicBool>,paused:bool,
 tx:mpsc::Sender<Event>,rx:mpsc::Receiver<Event>,total:usize,notice:String,confirm:bool,
}
impl App{
 fn new(cc:&eframe::CreationContext<'_>)->Self{
 let mut style=(*cc.egui_ctx.style()).clone();style.spacing.item_spacing=egui::vec2(10.,7.);style.spacing.button_padding=egui::vec2(14.,6.);
 style.visuals=egui::Visuals::light();style.visuals.selection.bg_fill=Color32::from_rgb(36,89,169);style.visuals.panel_fill=Color32::WHITE;cc.egui_ctx.set_style(style);
 let(tx,rx)=mpsc::channel();
 let mut app=Self{folder:None,entries:vec![],page:0,recursive:false,printers:vec![],printer:None,copies:1,busy:false,scanning:false,refreshing:false,stop_on_error:false,stop:Arc::new(AtomicBool::new(false)),pause:Arc::new(AtomicBool::new(false)),paused:false,tx,rx,total:0,notice:"Выберите папку с документами.".into(),confirm:false};
 app.refresh_printers(&cc.egui_ctx);app
 }
 fn refresh_printers(&mut self,ctx:&egui::Context){self.refreshing=true;let tx=self.tx.clone();let ctx=ctx.clone();thread::spawn(move||{let _=tx.send(Event::Printers(printing::printers()));ctx.request_repaint();});}
 fn scan(&mut self,folder:PathBuf,ctx:&egui::Context){
 self.scanning=true;self.total=0;self.page=0;self.entries.clear();self.notice="Чтение папки…".into();
 let tx=self.tx.clone();let ctx=ctx.clone();let recursive=self.recursive;
 thread::spawn(move||{let(files,skipped,errors)=scan_files(&folder,recursive);let _=tx.send(Event::Scan(folder,files,skipped,errors));ctx.request_repaint();});
 }
 fn start(&mut self,ctx:&egui::Context){
 let Some(printer)=self.printer.clone()else{return};
 if printing::is_virtual(&printer){self.notice="Выберите физический принтер.".into();return}
 let jobs:Vec<_>=self.entries.iter().enumerate().filter(|(_,e)|e.selected).map(|(i,e)|(i,e.path.clone())).collect();
 if jobs.is_empty(){return}
 if let Err(e)=printing::preflight(&jobs.iter().map(|(_,p)|p.clone()).collect::<Vec<_>>()){self.notice=e;return}
 self.total=jobs.len();self.busy=true;self.paused=false;self.stop.store(false,Ordering::SeqCst);self.pause.store(false,Ordering::SeqCst);
 for e in &mut self.entries{e.status=if e.selected{Status::Waiting}else{Status::Ready};e.detail.clear();}
 self.notice="Печать запущена. Документы отправляются по одному.".into();
 let(tx,ctx,stop,pause,copies,stop_on_error)=(self.tx.clone(),ctx.clone(),self.stop.clone(),self.pause.clone(),self.copies,self.stop_on_error);
 thread::spawn(move||{
 let emit=|i,s,d|{let _=tx.send(Event::Status(i,s,d));ctx.request_repaint();};
 for(i,p)in jobs{
 while pause.load(Ordering::SeqCst)&&!stop.load(Ordering::SeqCst){thread::sleep(Duration::from_millis(100));}
 if stop.load(Ordering::SeqCst){emit(i,Status::Cancelled,String::new());continue}
 emit(i,Status::Sending,String::new());
 match printing::print_file(&p,&printer,copies){Ok(msg)=>emit(i,Status::Sent,msg),Err(e)=>{emit(i,Status::Error,e);if stop_on_error{stop.store(true,Ordering::SeqCst);}}}
 }
 let _=tx.send(Event::Finished);ctx.request_repaint();
 });
 }
 fn poll(&mut self){while let Ok(event)=self.rx.try_recv(){match event{
 Event::Printers(result)=>{self.refreshing=false;match result{Ok(list)=>{if !self.printer.as_ref().is_some_and(|p|list.contains(p)){self.printer=list.iter().find(|p|!printing::is_virtual(p)).cloned()}self.printers=list;if self.printers.is_empty(){self.notice="Принтеры не найдены.".into();}},Err(e)=>{self.printers.clear();self.printer=None;self.notice=e;}}},
 Event::Scan(folder,files,skipped,errors)=>{self.scanning=false;self.folder=Some(folder);self.entries=files.into_iter().map(|path|Entry{path,selected:true,status:Status::Ready,detail:String::new()}).collect();self.notice=format!("Найдено: {}. Пропущено: {skipped}. Ошибок чтения: {errors}.",self.entries.len());},
 Event::Status(i,s,d)=>{if let Some(e)=self.entries.get_mut(i){e.status=s;e.detail=d;}},
 Event::Finished=>{self.busy=false;self.paused=false;self.notice="Обработка завершена. Отправленные задания остаются в очереди Windows.".into();}
 }}}
}
impl eframe::App for App{
 fn update(&mut self,ctx:&egui::Context,_frame:&mut eframe::Frame){
 self.poll();self.page=self.page.min(page_count(self.entries.len())-1);
 if self.busy&&ctx.input(|i|i.viewport().close_requested()){ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);self.notice="Сначала остановите обработку.".into();}
 let editable=!self.busy&&!self.scanning&&!self.confirm;
 let selected=self.entries.iter().filter(|e|e.selected).count();
 let count=|s|self.entries.iter().filter(|e|e.status==s).count();
 let sent=count(Status::Sent);let errors=count(Status::Error);let cancelled=count(Status::Cancelled);let done=sent+errors+cancelled;
 egui::CentralPanel::default().show(ctx,|ui|{
 ui.add_space(8.);
 ui.horizontal(|ui|{
 let(r,_)=ui.allocate_exact_size(egui::vec2(44.,44.),egui::Sense::hover());let p=ui.painter();let blue=Color32::from_rgb(36,89,169);let white=Color32::WHITE;let c=r.center();
 p.rect_filled(r,9.,blue);p.rect_filled(egui::Rect::from_center_size(c+egui::vec2(0.,-7.),egui::vec2(16.,13.)),2.,white);
 p.rect_filled(egui::Rect::from_center_size(c+egui::vec2(0.,2.),egui::vec2(24.,14.)),3.,white);
 p.rect_filled(egui::Rect::from_center_size(c+egui::vec2(0.,6.),egui::vec2(16.,12.)),1.,blue);
 p.rect_filled(egui::Rect::from_center_size(c+egui::vec2(0.,9.),egui::vec2(13.,10.)),1.,white);
 ui.vertical(|ui|{ui.label(RichText::new("BatchPrint").size(26.).strong());ui.weak("Массовая печать документов");});
 ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.weak("v1.4 Native");});
 });
 ui.separator();
 ui.horizontal(|ui|{
 if ui.add_enabled(editable,egui::Button::new("Выбрать папку")).clicked(){if let Some(folder)=rfd::FileDialog::new().pick_folder(){self.scan(folder,ctx);}}
 if ui.add_enabled(editable&&self.folder.is_some(),egui::Button::new("Обновить")).clicked(){if let Some(p)=self.folder.clone(){self.scan(p,ctx);}}
 if self.scanning{ui.spinner();}
 });
 egui::Frame::new().fill(Color32::from_rgb(243,245,248)).corner_radius(6.).inner_margin(9.).show(ui,|ui|{ui.set_min_width(ui.available_width());ui.add(egui::Label::new(self.folder.as_ref().map(|p|p.display().to_string()).unwrap_or_else(||"Папка не выбрана".into())).truncate());});
 if ui.add_enabled(editable,egui::Checkbox::new(&mut self.recursive,"Включая вложенные папки")).changed(){if let Some(p)=self.folder.clone(){self.scan(p,ctx);}}
 ui.add_enabled_ui(editable,|ui|{
 ui.horizontal(|ui|{
 ui.vertical(|ui|{ui.label("Выберите принтер");egui::ComboBox::from_id_salt("printers").width(300.).selected_text(self.printer.as_deref().unwrap_or("Выберите принтер")).show_ui(ui,|ui|{for p in &self.printers{ui.selectable_value(&mut self.printer,Some(p.clone()),p);}});});
 ui.vertical(|ui|{ui.label("Копий");ui.add(egui::DragValue::new(&mut self.copies).range(1..=99));});
 if ui.add_enabled(!self.refreshing,egui::Button::new("Обновить принтеры")).clicked(){self.refresh_printers(ctx);}if self.refreshing{ui.spinner();}
 });
 ui.checkbox(&mut self.stop_on_error,"Остановить очередь при ошибке");
 });
 ui.separator();
 ui.horizontal(|ui|{ui.label(RichText::new("Список документов").size(17.).strong());ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.weak(format!("Выбрано: {selected} из {}",self.entries.len()));});});
 ui.horizontal(|ui|{
 if ui.add_enabled(editable,egui::Button::new("Выбрать все")).clicked(){for e in &mut self.entries{e.selected=true;}}
 if ui.add_enabled(editable,egui::Button::new("Снять выделение")).clicked(){for e in &mut self.entries{e.selected=false;}}
 if ui.add_enabled(editable&&errors>0,egui::Button::new("Выбрать ошибки")).clicked(){for e in &mut self.entries{e.selected=e.status==Status::Error;}}
 });
 let pages=page_count(self.entries.len());let(start,end)=page_bounds(self.entries.len(),self.page);
 let h=(ui.available_height()-153.).clamp(120.,310.);
 egui::Frame::group(ui.style()).show(ui,|ui|{
 egui::ScrollArea::both().id_salt(("file_page",self.page)).max_height(h).auto_shrink([false,false]).show(ui,|ui|{
 ui.set_min_height(h);
 egui::Grid::new("files").striped(true).spacing([14.,8.]).min_col_width(30.).show(ui,|ui|{
 let mut all=!self.entries.is_empty()&&self.entries.iter().all(|e|e.selected);
 if ui.add_enabled(editable&&!self.entries.is_empty(),egui::Checkbox::without_text(&mut all)).changed(){for e in &mut self.entries{e.selected=all;}}
 for title in ["Имя файла","Формат","Статус"]{ui.label(RichText::new(title).strong());}ui.end_row();
 for e in self.entries.iter_mut().skip(start).take(end-start){
 ui.add_enabled(editable,egui::Checkbox::without_text(&mut e.selected));
 let label=self.folder.as_ref().and_then(|p|e.path.strip_prefix(p).ok()).unwrap_or(&e.path).display().to_string();
 let ext=printing::extension(&e.path);let color=match ext.as_str(){"pdf"=>Color32::from_rgb(192,71,71),"xls"|"xlsx"|"xlsm"|"xlsb"|"xlt"|"xltx"|"xltm"|"ods"|"csv"=>Color32::from_rgb(32,131,78),_=>Color32::from_rgb(54,118,187)};
 ui.horizontal(|ui|{ui.colored_label(color,"▣");ui.add_sized([360.,20.],egui::Label::new(label).truncate()).on_hover_text(e.path.display().to_string());});
 ui.label(ext.to_uppercase());ui.label(RichText::new(e.status.text()).color(e.status.color())).on_hover_text(&e.detail);ui.end_row();
 }
 });
 if self.entries.is_empty(){ui.weak("Выберите папку с документами.");}
 });
 });
 ui.horizontal(|ui|{
 if ui.add_enabled(self.page>0,egui::Button::new("«")).clicked(){self.page=0;}
 if ui.add_enabled(self.page>0,egui::Button::new("‹ Назад")).clicked(){self.page=self.page.saturating_sub(1);}
 ui.label(format!("Страница {} из {pages}",self.page+1));
 if ui.add_enabled(self.page+1<pages,egui::Button::new("Вперёд ›")).clicked(){self.page+=1;}
 if ui.add_enabled(self.page+1<pages,egui::Button::new("»")).clicked(){self.page=pages-1;}
 if end>0{ui.weak(format!("{}–{} из {}",start+1,end,self.entries.len()));}
 });
 ui.separator();
 ui.horizontal(|ui|{
 let can_start=editable&&!self.refreshing&&self.printer.is_some()&&selected>0;
 if ui.add_enabled(can_start,egui::Button::new(RichText::new(format!("Печатать ({selected})")).color(Color32::WHITE).strong()).fill(Color32::from_rgb(36,89,169))).clicked(){self.confirm=true;}
 if ui.add_enabled(self.busy&&!self.stop.load(Ordering::SeqCst),egui::Button::new(if self.paused{"Продолжить"}else{"Пауза"})).clicked(){self.paused=!self.paused;self.pause.store(self.paused,Ordering::SeqCst);self.notice=if self.paused{"Пауза после текущего файла."}else{"Обработка продолжается."}.into();}
 if ui.add_enabled(self.busy&&!self.stop.load(Ordering::SeqCst),egui::Button::new("Стоп")).clicked(){self.stop.store(true,Ordering::SeqCst);self.pause.store(false,Ordering::SeqCst);self.notice="Остановка после текущего файла. Уже отправленные задания не отменяются.".into();}
 });
 ui.add(egui::ProgressBar::new(if self.total>0{done as f32/self.total as f32}else{0.}).desired_height(9.));
 ui.horizontal(|ui|{ui.weak(format!("Отправлено: {sent} из {}",if self.total>0{self.total}else{selected}));ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{ui.weak(format!("Ошибок: {errors} · Отменено: {cancelled}"));});});
 ui.add(egui::Label::new(&self.notice).truncate()).on_hover_text(&self.notice);
 });
 if self.confirm{
 egui::Window::new("Подтверждение печати").collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER,[0.,0.]).show(ctx,|ui|{
 ui.label(format!("Документов: {selected} · Копий каждого: {}",self.copies));ui.label(format!("Принтер: {}",self.printer.as_deref().unwrap_or("—")));
 if self.entries.iter().any(|e|e.selected&&e.status==Status::Sent){ui.colored_label(Color32::from_rgb(170,90,10),"Ранее отправленные файлы будут напечатаны повторно.");}
 ui.horizontal(|ui|{if ui.button("Отправить на печать").clicked(){self.confirm=false;self.start(ctx);}if ui.button("Отмена").clicked(){self.confirm=false;}});
 });
 }
 if self.busy||self.scanning||self.refreshing{ctx.request_repaint_after(Duration::from_millis(150));}
 }
}
fn main()->eframe::Result<()>{
 let options=eframe::NativeOptions{viewport:egui::ViewportBuilder::default().with_inner_size([900.,790.]).with_min_inner_size([760.,680.]),..Default::default()};
 eframe::run_native("BatchPrint — Массовая печать",options,Box::new(|cc|Ok(Box::new(App::new(cc)))))
}
#[cfg(test)]mod tests{
 use super::*;
 #[test]fn pagination(){assert_eq!(page_bounds(0,0),(0,0));assert_eq!(page_bounds(7,0),(0,7));assert_eq!(page_count(200),20);assert_eq!(page_bounds(200,20),(190,200));assert_eq!(page_count(201),21);assert_eq!(page_bounds(201,20),(200,201));}
 #[test]fn real_folder_scan(){let d=tempfile::tempdir().unwrap();for i in 0..201{std::fs::write(d.path().join(format!("Отчёт [{i}].XLSX")),[]).unwrap();}std::fs::write(d.path().join("~$temp.xlsx"),[]).unwrap();std::fs::write(d.path().join("ignored.exe"),[]).unwrap();let sub=d.path().join("Вложенная");std::fs::create_dir(&sub).unwrap();std::fs::write(sub.join("Таблица.xls"),[]).unwrap();let(f,s,e)=scan_files(d.path(),false);assert_eq!((f.len(),s,e),(201,2,0));assert_eq!(scan_files(d.path(),true).0.len(),202);}
}
