//! Small native window around the converter (Windows only).
#![windows_subsystem = "windows"]

#[cfg(windows)]
mod gui {
    use native_windows_gui as nwg;
    use ncm_convertor::{Options, run};
    use nwg::{CheckBoxState, Event, EventData, TextBoxFlags};
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
        sync::mpsc::{Receiver, channel},
        thread,
    };

    enum Message {
        Line(String),
        Finished,
    }

    #[derive(Default)]
    struct App {
        window: nwg::Window,
        source_label: nwg::Label,
        source: nwg::TextInput,
        source_browse: nwg::Button,
        target_label: nwg::Label,
        target: nwg::TextInput,
        target_browse: nwg::Button,
        delete: nwg::CheckBox,
        preview: nwg::Button,
        start: nwg::Button,
        log: nwg::TextBox,
        notice: nwg::Notice,
        running: Cell<bool>,
        messages: RefCell<Option<Receiver<Message>>>,
    }

    impl App {
        fn build() -> Result<Self, nwg::NwgError> {
            let mut app = Self::default();
            nwg::Window::builder()
                .title("ncm-convertor")
                .size((660, 470))
                .center(true)
                .flags(
                    nwg::WindowFlags::WINDOW
                        | nwg::WindowFlags::MINIMIZE_BOX
                        | nwg::WindowFlags::VISIBLE,
                )
                .build(&mut app.window)?;
            let window = &app.window;

            for (y, text, label, input, browse) in [
                (
                    15,
                    "Source folder",
                    &mut app.source_label,
                    &mut app.source,
                    &mut app.source_browse,
                ),
                (
                    50,
                    "Target folder",
                    &mut app.target_label,
                    &mut app.target,
                    &mut app.target_browse,
                ),
            ] {
                nwg::Label::builder()
                    .text(text)
                    .position((15, y + 3))
                    .size((95, 22))
                    .parent(window)
                    .build(label)?;
                nwg::TextInput::builder()
                    .position((115, y))
                    .size((435, 25))
                    .parent(window)
                    .build(input)?;
                nwg::Button::builder()
                    .text("Browse...")
                    .position((560, y - 1))
                    .size((85, 27))
                    .parent(window)
                    .build(browse)?;
            }
            nwg::CheckBox::builder()
                .text("Delete duplicates from source (to Recycle Bin)")
                .check_state(CheckBoxState::Checked)
                .position((115, 88))
                .size((330, 25))
                .parent(window)
                .build(&mut app.delete)?;
            nwg::Button::builder()
                .text("Preview")
                .position((465, 86))
                .size((85, 29))
                .parent(window)
                .build(&mut app.preview)?;
            nwg::Button::builder()
                .text("Start")
                .position((560, 86))
                .size((85, 29))
                .parent(window)
                .build(&mut app.start)?;
            nwg::TextBox::builder()
                .flags(TextBoxFlags::VISIBLE | TextBoxFlags::VSCROLL | TextBoxFlags::AUTOVSCROLL)
                .readonly(true)
                .limit(usize::MAX >> 33)
                .position((15, 128))
                .size((630, 327))
                .parent(window)
                .build(&mut app.log)?;
            nwg::Notice::builder()
                .parent(window)
                .build(&mut app.notice)?;
            Ok(app)
        }

        fn browse(&self, input: &nwg::TextInput) {
            let mut dialog = nwg::FileDialog::default();
            let built = nwg::FileDialog::builder()
                .title("Select a folder")
                .action(nwg::FileDialogAction::OpenDirectory)
                .build(&mut dialog);
            if built.is_ok()
                && dialog.run(Some(&self.window))
                && let Ok(path) = dialog.get_selected_item()
            {
                input.set_text(&path.to_string_lossy());
            }
        }

        fn start(&self, dry_run: bool) {
            // Paths copied from Explorer come with quotes.
            let path = |input: &nwg::TextInput| input.text().trim().trim_matches('"').to_owned();
            let (source, target) = (path(&self.source), path(&self.target));
            self.log.clear();
            if source.is_empty() || target.is_empty() {
                self.log
                    .appendln("Please choose a source and a target folder.");
                return;
            }
            let options = Options {
                source: source.into(),
                target: target.into(),
                keep_duplicates: self.delete.check_state() != CheckBoxState::Checked,
                dry_run,
                ..Default::default()
            };
            self.set_running(true);
            let (sender, receiver) = channel();
            *self.messages.borrow_mut() = Some(receiver);
            let notice = self.notice.sender();
            thread::spawn(move || {
                let send = |message| {
                    let _ = sender.send(message);
                    notice.notice();
                };
                if let Err(e) = run(&options, &|line| send(Message::Line(line.to_owned()))) {
                    send(Message::Line(format!("Error: {e}")));
                }
                send(Message::Finished);
            });
        }

        fn receive(&self) {
            let mut text = String::new();
            let mut finished = false;
            if let Some(messages) = &*self.messages.borrow() {
                for message in messages.try_iter() {
                    match message {
                        Message::Line(line) => text += &(line + "\r\n"),
                        Message::Finished => finished = true,
                    }
                }
            }
            if !text.is_empty() {
                self.log.append(&text);
            }
            if finished {
                self.set_running(false);
            }
        }

        fn set_running(&self, running: bool) {
            self.running.set(running);
            self.source.set_enabled(!running);
            self.source_browse.set_enabled(!running);
            self.target.set_enabled(!running);
            self.target_browse.set_enabled(!running);
            self.delete.set_enabled(!running);
            self.preview.set_enabled(!running);
            self.start.set_enabled(!running);
        }

        fn handle(&self, event: Event, data: &EventData, handle: nwg::ControlHandle) {
            match event {
                Event::OnButtonClick if handle == self.source_browse => self.browse(&self.source),
                Event::OnButtonClick if handle == self.target_browse => self.browse(&self.target),
                Event::OnButtonClick if handle == self.preview => self.start(true),
                Event::OnButtonClick if handle == self.start => self.start(false),
                Event::OnNotice => self.receive(),
                Event::OnWindowClose if handle == self.window => {
                    if self.running.get() {
                        if let EventData::OnWindowClose(close) = data {
                            close.close(false);
                        }
                        nwg::modal_info_message(
                            &self.window,
                            "ncm-convertor",
                            "Still working, please wait until it is done.",
                        );
                    } else {
                        nwg::stop_thread_dispatch();
                    }
                }
                _ => {}
            }
        }
    }

    pub fn main() -> Result<(), nwg::NwgError> {
        #[allow(deprecated)] // the alternative is a manifest, which needs a resource compiler
        unsafe {
            nwg::set_dpi_awareness()
        };
        nwg::init()?;
        let mut font = nwg::Font::default();
        nwg::Font::builder()
            .family("Segoe UI")
            .size(17)
            .build(&mut font)?;
        nwg::Font::set_global_default(Some(font));

        let app = Rc::new(App::build()?);
        app.source.set_focus();
        let weak = Rc::downgrade(&app);
        let handler = nwg::full_bind_event_handler(&app.window.handle, move |event, data, h| {
            if let Some(app) = weak.upgrade() {
                app.handle(event, &data, h);
            }
        });
        nwg::dispatch_thread_events();
        nwg::unbind_event_handler(&handler);
        Ok(())
    }
}

#[cfg(windows)]
fn main() {
    if let Err(e) = gui::main() {
        native_windows_gui::fatal_message("ncm-convertor", &e.to_string());
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The window is only available on Windows, please use ncm-convertor instead.");
}
