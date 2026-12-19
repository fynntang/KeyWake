//! No production clipboard implementation is linked into this test.
use super::*;
use keywake_clipboard_core::Picture;
use keywake_ui as ui;
use std::{
    cell::{Cell, RefCell},
    fs,
};

fn private_desktop() {
    use windows_sys::Win32::System::{StationsAndDesktops::*, Threading::GetCurrentThreadId};
    let expected =
        std::env::var("KEYWAKE_PRIVATE_DESKTOP").expect("requires a private test desktop");
    assert!(expected.to_ascii_lowercase().starts_with("keywake") && expected.len() > 24);
    let mut name = [0; 128];
    let mut len = 0;
    unsafe {
        assert_ne!(
            GetUserObjectInformationW(
                GetThreadDesktop(GetCurrentThreadId()),
                UOI_NAME,
                name.as_mut_ptr().cast(),
                size_of_val(&name) as u32,
                &mut len
            ),
            0
        );
    }
    let end = name.iter().position(|v| *v == 0).unwrap();
    assert_eq!(String::from_utf16(&name[..end]).unwrap(), expected);
}

fn snapshot(name: &str, w: &mut Window, cx: &mut App) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/window-tests");
    fs::create_dir_all(&dir).unwrap();
    let _ = w.draw(cx);
    w.render_to_image()
        .unwrap()
        .save(dir.join(format!("{name}.png")))
        .unwrap();
}

#[derive(Default)]
struct Fake {
    sequence: Cell<u32>,
    content: RefCell<Option<Content>>,
    reads: Cell<usize>,
    checks: Cell<usize>,
}

impl Backend for Fake {
    fn sequence(&self) -> ClipResult<u32> {
        self.checks.set(self.checks.get() + 1);
        Ok(self.sequence.get())
    }
    fn read(&self) -> ClipResult<Option<Content>> {
        self.reads.set(self.reads.get() + 1);
        Ok(self.content.borrow().clone())
    }
    fn write(&self, c: &Content) -> ClipResult<()> {
        self.content.replace(Some(c.clone()));
        self.sequence.set(self.sequence.get() + 1);
        Ok(())
    }
}

fn sample_image() -> Content {
    let mut data = vec![0; 40];
    data[0] = 40;
    data[4..8].copy_from_slice(&420u32.to_le_bytes());
    data[8] = 120;
    data[12] = 1;
    data[14] = 32;
    for y in 0..120 {
        for x in 0..420 {
            let v = (x as f64 / 32.).sin() * 16. + 48.;
            let color = if y as f64 <= v {
                [153, 131, 54, 255]
            } else if (y as f64) < (x as f64 / 38.).cos() * 19. + 72. {
                [202, 214, 142, 255]
            } else if (x - 320) * (x - 320) + (y - 85) * (y - 85) < 360 {
                [119, 202, 255, 255]
            } else {
                [238, 240, 209, 255]
            };
            data.extend(color);
        }
    }
    Content::Image(Picture::from_dib(&data).unwrap())
}

struct Preview(Entity<Board>);

fn verify_ok(board: &mut Board, w: &mut Window, cx: &mut Context<Board>) {
    let ticket = board.begin_verification(cx).unwrap();
    board.complete_verification(ticket, Ok(()), w, cx);
    assert!(board.query.is_some());
}

// One synthetic on-disk snapshot keeps the full-capacity test independent of
// clipboard APIs and avoids 500 durable writes on the UI thread.
fn fill_history(dir: &std::path::Path) {
    let mut dib = vec![0; 44];
    dib[0] = 40;
    dib[4] = 1;
    dib[8] = 1;
    dib[12] = 1;
    dib[14] = 32;
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let items: Vec<Clip> = (1..=500u64)
        .rev()
        .map(|id| {
            dib[40] = id as u8;
            let content = match id {
                1..=100 => Content::Image(Picture::from_dib(&dib).unwrap()),
                101..=200 => Content::Files(vec![format!(r"C:\Samples\example-{id}.txt")]),
                _ => Content::Text(format!("Sample {id}")),
            };
            Clip {
                id,
                content,
                favorite: true,
                time,
            }
        })
        .collect();
    let doc = serde_json::json!({"version":1, "next_id":501, "items":items});
    fs::write(dir.join("clips.json"), doc.to_string()).unwrap();
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        ui::frame().child(self.0.clone())
    }
}

#[core::prelude::v1::test]
#[ignore = "requires a private Windows test desktop"]
fn clipboard_smoke() {
    private_desktop();
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().to_owned();
    let finished = data.join("finished");
    gpui_kit::application().with_assets(assets::Assets).run(move|cx|{
        ui::init(cx);
        ui::configure_language(keywake_sdk::Language::Zh);
        ui::apply_theme(keywake_protocol::Appearance::Light,cx);
        let fake=Rc::new(Fake::default());
        let source=fake.clone();
        let path=data.clone();
        let mut options = ui::options(cx,"Clipboard test",570.);
        options.window_min_size = Some(size(px(440.), px(300.)));
        options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(None, size(px(440.),px(570.)),cx)));
        let task=gpui_kit::open_window(options,cx,move|w,cx|{
            ui::configure_surface(w,cx);
            let view=cx.new(|cx|Board::start(Some((path.clone(),path.join("config"))),Some(source),w,cx));
            cx.new(|_|Preview(view))
        });
        cx.spawn(async move|cx|{
            let (window,root)=task.await.unwrap();
            let clock=cx.background_executor().clone();
            let wait=||clock.timer(Duration::from_millis(170));
            wait().await;
            let board=window.update(cx,|_,w,cx|{
                assert!(w.viewport_size().width <= px(441.));
                snapshot("locked-empty-zh",w,cx);
                let board=root.read(cx).0.clone();
                board.update(cx,|this,cx|{
                    assert!(this.query.is_none());
                    for error in [keywake_identity::Error::Canceled,keywake_identity::Error::Failed,keywake_identity::Error::Unavailable] {
                        let ticket=this.begin_verification(cx).unwrap();
                        this.complete_verification(ticket,Err(error),w,cx);
                        assert!(this.query.is_none());
                    }
                    let ticket=this.begin_verification(cx).unwrap();
                    this.privacy.simulated_lock=true;
                    this.complete_verification(ticket,Ok(()),w,cx);
                    assert!(this.query.is_none());
                    verify_ok(this,w,cx);
                });
                snapshot("inline-empty-zh",w,cx);
                ui::configure_language(keywake_sdk::Language::En);
                board.update(cx,|this,cx| this.changed(w,cx));
                snapshot("inline-empty-en",w,cx);
                ui::configure_language(keywake_sdk::Language::Zh);
                board.update(cx,|this,cx|{
                    this.changed(w,cx);
                    fake.write(&Content::Text("旧内容".into())).unwrap();
                    this.poll(cx);
                    assert!(!this.recording());
                    this.toggle(cx);
                    assert!(!this.authorized() && !this.recording());
                    assert_eq!(fake.checks.get(),0);
                    this.update_options(Some(serde_json::json!({"consent":true})),cx);
                    assert!(this.recording());
                    this.poll(cx);
                    assert_eq!(fake.reads.get(),0);
                    for item in [
                        Content::Text("查阅资料".into()),
                        Content::Files(vec![r"C:\Samples\插画集.pdf".into(),r"C:\Samples\目录.xlsx".into()]),
                        sample_image(),
                        Content::Text("周六 14:30，在图书馆门口集合。".into()),
                    ]{
                        fake.write(&item).unwrap();
                        this.poll(cx);
                    }
                    assert_eq!(this.items().len(),4);
                    this.change(cx,|h|h.favorite(4));
                    this.choose(4,false,w,cx);
                });
                board
            }).unwrap();
            wait().await;
            window.update(cx,|_,w,cx|{
                snapshot("inline-recording-zh",w,cx);
                board.update(cx,|this,cx|{
                    this.query.as_ref().unwrap().update(cx,|q,cx|q.set_value("图书馆",w,cx));
                    this.privacy.simulated_lock=true;
                    this.poll(cx);
                    assert!(this.query.is_none() && this.selected.is_empty() && this.pictures.is_empty());
                    let before=fake.sequence.get();
                    this.copy(false,cx);
                    this.change(cx,|h|h.clear(true));
                    assert_eq!(fake.sequence.get(),before);
                    assert!(this.recording() && this.items().is_empty() && this.visible(cx).is_empty());
                    fake.write(&Content::Text("后台新记录".into())).unwrap();
                    this.poll(cx);
                    assert_eq!(this.history.as_ref().unwrap().items().len(),5);
                });
                snapshot("locked-recording-zh",w,cx);
                board.update(cx,|this,cx|{
                    verify_ok(this,w,cx);
                    assert_eq!(this.visible(cx).len(),5);
                    this.change(cx,|h|h.delete(&[5]));
                    this.lock(cx);
                    this.focus(w,cx);
                    assert!(this.query.is_none());
                    verify_ok(this,w,cx);
                    let config = this.config.clone().unwrap();
                    assert_eq!(this.history.as_ref().unwrap().days(),7);
                    keywake_sdk::options::patch(&config, serde_json::json!({"days":3})).unwrap();
                    this.update_options(None,cx);
                    assert_eq!(this.history.as_ref().unwrap().days(),3);
                    keywake_sdk::options::patch(&config, serde_json::json!({"consent":false})).unwrap();
                    this.update_options(None,cx);
                    let before=(fake.checks.get(),fake.reads.get());
                    this.toggle(cx);
                    this.poll(cx);
                    assert!(!this.authorized() && !this.recording());
                    assert_eq!(before,(fake.checks.get(),fake.reads.get()));
                    assert!(this.query.is_none() && this.items().is_empty());
                });
                snapshot("locked-revoked-zh",w,cx);
                board.update(cx,|this,cx|{
                    verify_ok(this,w,cx);
                    assert_eq!(this.items().len(),4);
                    assert!(!this.recording());
                    this.choose(4,false,w,cx);
                    for enabled in [false,true] {
                        this.update_options(Some(serde_json::json!({"enabled":enabled,"consent":false})),cx);
                        let before = (fake.checks.get(),fake.reads.get());
                        fake.write(&Content::Text("not to be imported".into())).unwrap();
                        this.poll(cx);
                        assert_eq!(before,(fake.checks.get(),fake.reads.get()));
                        this.update_options(Some(serde_json::json!({"consent":true})),cx);
                        this.update_options(None,cx);
                        assert_eq!(this.recording(),enabled);
                        this.poll(cx);
                        assert_eq!(fake.reads.get(),before.1);
                        if !enabled {assert_eq!(fake.checks.get(),before.0);}
                    }
                    verify_ok(this,w,cx);
                    this.choose(4,false,w,cx);
                });
                ui::configure_language(keywake_sdk::Language::En);
                board.update(cx,|this,cx|{
                    this.panel = Panel::Confirm;
                    this.changed(w,cx);
                });
                snapshot("inline-confirm-en",w,cx);
                board.update(cx,|this,cx|{
                    this.panel = Panel::None;
                    cx.notify();
                });
                board.update(cx,|this,cx|{
                    this.choose(1,true,w,cx);
                    this.copy(false,cx);
                    assert!(matches!(fake.content.borrow().as_ref(),Some(Content::Text(s)) if s=="周六 14:30，在图书馆门口集合。\r\n查阅资料"));
                    this.poll(cx);
                    assert_eq!(this.items().len(),4);
                    this.toggle(cx);
                    fake.write(&Content::Text("暂停时".into())).unwrap();
                    this.poll(cx);
                    assert_eq!(this.items().len(),4);
                    this.query.as_ref().unwrap().update(cx,|q,cx|q.set_value("图书馆",w,cx));
                });
            }).unwrap();
            wait().await;
            window.update(cx,|_,w,cx|{
                board.update(cx,|this,cx|{
                    assert_eq!(this.visible(cx),vec![4]);
                    this.change(cx,|h|h.clear(false));
                    assert_eq!(this.items().len(),1);
                    assert!(this.items()[0].favorite);
                    this.query.as_ref().unwrap().update(cx,|q,cx|q.set_value("",w,cx));
                    fill_history(&data);
                    *this=Board::start(Some((data.clone(),data.join("config"))),Some(fake.clone()),w,cx);
                    assert!(this.legacy);
                    this.update_options(Some(serde_json::json!({"consent":false})),cx);
                    assert!(this.begin_verification(cx).is_none());
                    this.update_options(Some(serde_json::json!({"consent":true,"enabled":true})),cx);
                    let ticket=this.begin_verification(cx).unwrap();
                    this.complete_verification(ticket,Err(keywake_identity::Error::Canceled),w,cx);
                    assert!(keywake_clipboard_core::legacy(&data).unwrap());
                    assert!(!this.recording());
                });
                snapshot("locked-migrate-en",w,cx);
                board.update(cx,|this,cx|{
                    verify_ok(this,w,cx);
                    assert!(!keywake_clipboard_core::legacy(&data).unwrap());
                    assert!(this.recording());
                    assert_eq!(this.items().len(),500);
                    assert_eq!(FILTERS.map(|f| this.items().iter().filter(|c| c.matches(f,"")).count()),[500,300,100,100,500]);
                    this.filter=Filter::Text;
                    this.reset(cx);
                });
                ui::apply_theme(keywake_protocol::Appearance::Dark,cx);
                snapshot("inline-500-en-dark",w,cx);
                board.update(cx,|this,cx|{
                    this.toggle(cx);
                    assert!(!this.recording());
                });
                snapshot("inline-paused-en-dark",w,cx);
                board.update(cx,|this,cx|this.toggle(cx));
                ui::configure_language(keywake_sdk::Language::Zh);
                ui::apply_theme(keywake_protocol::Appearance::Light,cx);
                board.update(cx,|this,cx|{
                    this.panel = Panel::None;
                    this.changed(w,cx);
                });
                snapshot("inline-500-zh",w,cx);
                board.update(cx,|this,cx|{
                    this.toggle(cx);
                    this.change(cx,|h|h.delete(&(1..500).collect::<Vec<_>>()));
                });
                w.remove_window();
            }).unwrap();
            fs::write(data.join("finished"),"ok").unwrap();
        }).detach();
    });
    assert!(finished.is_file());
    assert_eq!(
        keywake_sdk::options::panel(
            &keywake_sdk::options::read(&dir.path().join("config")).unwrap()
        )
        .unwrap(),
        (false, 3)
    );
    assert_eq!(History::load(dir.path()).unwrap().items().len(), 1);
}
