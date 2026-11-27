use x11rb::connection::Connection;
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use std::os::unix::io::{AsRawFd, RawFd};
use x11rb::protocol::Event;
use x11rb::errors::ReplyError;

pub struct WindowInfo {
    pub class: String,
    pub title: String,
}

pub struct Atoms {
    pub net_active_window: Atom,
    pub wm_class: Atom,
    pub net_wm_name: Atom,
    pub wm_name: Atom,
    pub net_wm_state: Atom,
    pub net_wm_state_above: Atom,
    pub net_wm_window_type: Atom,
    pub net_wm_window_type_notification: Atom,
    pub utf8_string: Atom,
}

impl Atoms {
    pub fn intern(conn: &RustConnection) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Atoms {
            net_active_window: conn.intern_atom(false, b"_NET_ACTIVE_WINDOW")?.reply()?.atom,
            wm_class: conn.intern_atom(false, b"WM_CLASS")?.reply()?.atom,
            net_wm_name: conn.intern_atom(false, b"_NET_WM_NAME")?.reply()?.atom,
            wm_name: conn.intern_atom(false, b"WM_NAME")?.reply()?.atom,
            net_wm_state: conn.intern_atom(false, b"_NET_WM_STATE")?.reply()?.atom,
            net_wm_state_above: conn.intern_atom(false, b"_NET_WM_STATE_ABOVE")?.reply()?.atom,
            net_wm_window_type: conn.intern_atom(false, b"_NET_WM_WINDOW_TYPE")?.reply()?.atom,
            net_wm_window_type_notification: conn.intern_atom(false, b"_NET_WM_WINDOW_TYPE_NOTIFICATION")?.reply()?.atom,
            utf8_string: conn.intern_atom(false, b"UTF8_STRING")?.reply()?.atom,
        })
    }
}

pub struct X11Monitor {
    pub conn: RustConnection,
    pub root: Window,
    pub atoms: Atoms,
    pub pending_window: Option<Window>,
}

impl X11Monitor {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let (conn, screen_num) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen_num].root;
        
        // Request property change notifications on root window
        conn.change_window_attributes(
            root,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY | EventMask::PROPERTY_CHANGE),
        )?.check()?;

        let atoms = Atoms::intern(&conn)?;

        Ok(X11Monitor {
            conn,
            root,
            atoms,
            pending_window: None,
        })
    }

    #[allow(dead_code)]
    pub fn fd(&self) -> RawFd {
        self.conn.stream().as_raw_fd()
    }

    fn get_floating_window(&self) -> Result<Option<Window>, Box<dyn std::error::Error>> {
        let mut queue = vec![self.root];
        
        while let Some(w) = queue.pop() {
            // Handle BadWindow errors when querying tree
            let children = match self.conn.query_tree(w)?.reply() {
                Ok(tree) => tree.children,
                Err(ReplyError::X11Error(e)) if e.error_code == 3 => { // BadWindow
                    // Window was destroyed, skip it
                    continue;
                }
                Err(e) => return Err(e.into()),
            };
            queue.extend(children);

            // Handle BadWindow errors when getting properties
            let state = match self.conn.get_property(
                false,
                w,
                self.atoms.net_wm_state,
                AtomEnum::ATOM,
                0,
                1,
            )?.reply() {
                Ok(prop) => prop,
                Err(ReplyError::X11Error(e)) if e.error_code == 3 => { // BadWindow
                    // Window was destroyed, skip it
                    continue;
                }
                Err(e) => return Err(e.into()),
            };

            if let Some(state_atom) = state.value32().and_then(|mut v| v.next()) {
                if state_atom == self.atoms.net_wm_state_above {
                    let wm_type = match self.conn.get_property(
                        false,
                        w,
                        self.atoms.net_wm_window_type,
                        AtomEnum::ATOM,
                        0,
                        32,
                    )?.reply() {
                        Ok(prop) => prop,
                        Err(ReplyError::X11Error(e)) if e.error_code == 3 => { // BadWindow
                            // Window was destroyed, skip it
                            continue;
                        }
                        Err(e) => return Err(e.into()),
                    };

                    let is_notification = wm_type.value32()
                        .map(|mut v| v.any(|atom| atom == self.atoms.net_wm_window_type_notification))
                        .unwrap_or(false);

                    if !is_notification {
                        return Ok(Some(w));
                    }
                }
            }
        }

        Ok(None)
    }

    fn get_active_window(&self) -> Result<Option<Window>, Box<dyn std::error::Error>> {
        // Check for floating window first
        if let Some(win) = self.get_floating_window()? {
            return Ok(Some(win));
        }

        // Use _NET_ACTIVE_WINDOW
        let prop = self.conn.get_property(
            false,
            self.root,
            self.atoms.net_active_window,
            AtomEnum::WINDOW,
            0,
            1,
        )?.reply()?;

        if let Some(win_id) = prop.value32().and_then(|mut v| v.next()) {
            // Check for valid window (not 0 or None)
            if win_id != 0 && win_id != x11rb::NONE {
                return Ok(Some(Window::from(win_id)));
            }
        }

        // Fallback to input focus
        let focus = self.conn.get_input_focus()?.reply()?.focus;
        // Validate focus is not root or None
        if focus != self.root && focus != x11rb::NONE {
            return Ok(Some(focus));
        }

        Ok(None)
    }

    fn get_window_info(&self, win: Window) -> Result<Option<WindowInfo>, Box<dyn std::error::Error>> {
        let mut current_win = Some(win);

        while let Some(w) = current_win {
            // Try to get WM_CLASS - handle BadWindow errors gracefully
            let class_prop = match self.conn.get_property(
                false,
                w,
                self.atoms.wm_class,
                AtomEnum::STRING,
                0,
                1024,
            )?.reply() {
                Ok(prop) => prop,
                Err(ReplyError::X11Error(e)) if e.error_code == 3 => { // BadWindow
                    // Window was destroyed, skip it
                    break;
                }
                Err(e) => return Err(e.into()),
            };

            if let Some(class_iter) = class_prop.value8() {
                let class_bytes: Vec<u8> = class_iter.collect();
                let class_str = String::from_utf8_lossy(&class_bytes);
                let parts: Vec<&str> = class_str.split('\0').collect();
                if parts.len() >= 2 && !parts[1].is_empty() {
                    let title = self.get_window_title(w)?;
                    return Ok(Some(WindowInfo {
                        class: parts[1].to_string(),
                        title,
                    }));
                }
            }

            // Walk up the window tree - handle BadWindow errors gracefully
            let tree = match self.conn.query_tree(w)?.reply() {
                Ok(t) => t,
                Err(ReplyError::X11Error(e)) if e.error_code == 3 => { // BadWindow
                    // Window was destroyed, stop walking
                    break;
                }
                Err(e) => return Err(e.into()),
            };
            current_win = tree.parent.into();
        }

        Ok(None)
    }

    fn get_window_title(&self, win: Window) -> Result<String, Box<dyn std::error::Error>> {
        // Try _NET_WM_NAME first (uses UTF8_STRING) - handle BadWindow errors gracefully
        let prop1 = match self.conn.get_property(
            false,
            win,
            self.atoms.net_wm_name,
            self.atoms.utf8_string,
            0,
            1024,
        )?.reply() {
            Ok(prop) => Some(prop),
            Err(ReplyError::X11Error(e)) if e.error_code == 3 => { // BadWindow
                // Window was destroyed, return empty title
                return Ok(String::new());
            }
            Err(e) => return Err(e.into()),
        };

        if let Some(prop1) = prop1 {
            let title1 = if let Some(bytes_iter) = prop1.value8() {
                let bytes: Vec<u8> = bytes_iter.collect();
                String::from_utf8(bytes).ok()
            } else {
                None
            };

            if let Some(title) = title1 {
                if !title.is_empty() {
                    return Ok(title);
                }
            }
        }

        // Fallback to WM_NAME - handle BadWindow errors gracefully
        let prop2 = match self.conn.get_property(
            false,
            win,
            self.atoms.wm_name,
            AtomEnum::STRING,
            0,
            1024,
        )?.reply() {
            Ok(prop) => prop,
            Err(ReplyError::X11Error(e)) if e.error_code == 3 => { // BadWindow
                // Window was destroyed, return empty title
                return Ok(String::new());
            }
            Err(e) => return Err(e.into()),
        };

        let bytes: Option<Vec<u8>> = prop2.value8().map(|iter| iter.collect());
        drop(prop2); // Explicitly drop prop2 before using bytes
        
        if let Some(bytes) = bytes {
            String::from_utf8(bytes).map_err(|e| e.into())
        } else {
            Ok(String::new())
        }
    }

    pub fn handle_event(&mut self, event: Event) -> Result<Option<WindowInfo>, Box<dyn std::error::Error>> {
        match event {
            Event::PropertyNotify(ev) => {
                // Handle _NET_ACTIVE_WINDOW changes on root window
                if ev.window == self.root && ev.atom == self.atoms.net_active_window {
                    if let Some(win) = self.get_active_window()? {
                        if let Some(info) = self.get_window_info(win)? {
                            self.pending_window = None;
                            return Ok(Some(info));
                        } else {
                            // Properties not ready, track as pending
                            self.subscribe_to_window(win)?;
                        }
                    }
                }
                // Handle property changes on pending window
                else if let Some(pending) = self.pending_window {
                    if ev.window == pending
                        && (ev.atom == self.atoms.wm_class
                            || ev.atom == self.atoms.net_wm_name
                            || ev.atom == self.atoms.wm_name)
                    {
                        if let Some(info) = self.get_window_info(pending)? {
                            self.pending_window = None;
                            return Ok(Some(info));
                        }
                    }
                }
            }
            Event::FocusIn(_) | Event::FocusOut(_) => {
                if let Some(win) = self.get_active_window()? {
                    if let Some(info) = self.get_window_info(win)? {
                        self.pending_window = None;
                        return Ok(Some(info));
                    } else {
                        // Properties not ready, track as pending
                        self.subscribe_to_window(win)?;
                    }
                }
            }
            _ => {}
        }
        Ok(None)
    }

    /// Subscribe to property change events on a window, handling BadWindow gracefully
    fn subscribe_to_window(&mut self, win: Window) -> Result<(), Box<dyn std::error::Error>> {
        match self.conn.change_window_attributes(
            win,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?.check() {
            Ok(_) => {
                self.pending_window = Some(win);
            }
            Err(ReplyError::X11Error(e)) if e.error_code == 3 => {
                // Window was destroyed, skip it
                self.pending_window = None;
            }
            Err(e) => return Err(e.into()),
        }
        Ok(())
    }

    pub fn process_events(&mut self) -> Result<Option<WindowInfo>, Box<dyn std::error::Error>> {
        // Flush any pending events
        self.conn.flush()?;

        // Process all available events (non-blocking)
        while let Ok(event) = self.conn.poll_for_event() {
            if let Some(event) = event {
                if let Some(info) = self.handle_event(event)? {
                    return Ok(Some(info));
                }
            } else {
                break;
            }
        }

        Ok(None)
    }
}
