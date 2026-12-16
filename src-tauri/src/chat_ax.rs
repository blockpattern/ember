//! Automatic Claude Desktop *Chat* detection via the macOS Accessibility API.
//!
//! A dedicated thread finds the Claude app process, asks Chromium/Electron to build its
//! web accessibility tree (`AXManualAccessibility`), walks it with hard limits and looks for
//! the "Stop response" button that claude.ai shows while a reply is streaming. Only state
//! decisions leave this module; message text is never logged or stored.
//!
//! Layout: `logic` (pure, platform neutral, unit tested), `imp` (macOS FFI + polling thread).

use tauri::AppHandle;

/// Pure classifier and emission state machine. No AX types in here.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod logic {
    use std::time::{Duration, Instant};

    /// One accessibility node, reduced to what the classifier needs.
    #[derive(Clone, Debug)]
    pub struct Node {
        pub role: String,
        /// title + description + value (+ help) joined by spaces.
        pub text: String,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Activity {
        pub state: &'static str,
        pub detail: Option<String>,
    }

    fn is_button(role: &str) -> bool {
        role.to_ascii_lowercase().contains("button")
    }

    fn is_label_like(role: &str) -> bool {
        let r = role.to_ascii_lowercase();
        r.contains("statictext")
            || r.contains("button")
            || r.contains("group")
            || r.contains("heading")
            || r == "text"
    }

    /// True for the label shape of a stop button: "Stop", "Stop response", ...
    fn is_stop_label(text: &str) -> bool {
        let t = text.trim().to_lowercase();
        const FORMS: [&str; 7] = [
            "stop response",
            "stop generating",
            "stop streaming",
            "stop generation",
            "stop task",
            "stop claude",
            "stop",
        ];
        FORMS.iter().any(|f| {
            t.strip_prefix(f)
                .is_some_and(|rest| rest.chars().next().is_none_or(|c| !c.is_alphanumeric()))
        })
    }

    /// Category of a tool-status line, with `present` = in-progress wording.
    fn tool_category(text: &str) -> Option<(&'static str, bool)> {
        let t = text.trim().to_lowercase();
        if t.is_empty() || t.chars().count() > 80 {
            return None;
        }
        let first = t.split(|c: char| !c.is_alphabetic()).next().unwrap_or("");
        let present = matches!(
            first,
            "using"
                | "calling"
                | "searching"
                | "reading"
                | "running"
                | "creating"
                | "writing"
                | "editing"
                | "updating"
                | "fetching"
                | "viewing"
                | "opening"
                | "executing"
                | "analyzing"
                | "analysing"
        );
        let past = matches!(
            first,
            "used"
                | "called"
                | "searched"
                | "read"
                | "ran"
                | "created"
                | "wrote"
                | "edited"
                | "updated"
                | "fetched"
                | "viewed"
                | "opened"
                | "executed"
                | "analyzed"
                | "analysed"
        );
        if !present && !past {
            return None;
        }
        let has = |w: &[&str]| w.iter().any(|x| t.contains(x));
        let cat = if has(&[
            "web search",
            "the web",
            "web fetch",
            "browsing",
            "http",
            "url",
            "website",
            "web page",
        ]) || matches!(first, "fetching" | "fetched")
        {
            "browsing"
        } else if matches!(first, "searching" | "searched")
            && has(&[
                "file",
                "project",
                "knowledge",
                "conversation",
                "chat",
                "document",
                "drive",
            ])
        {
            "searching"
        } else if matches!(
            first,
            "creating"
                | "created"
                | "writing"
                | "wrote"
                | "editing"
                | "edited"
                | "updating"
                | "updated"
        ) && has(&["file", "artifact", "document", "code", "script"])
        {
            "coding"
        } else if matches!(
            first,
            "reading" | "read" | "viewing" | "viewed" | "opening" | "opened"
        ) && has(&[
            "file",
            "document",
            "pdf",
            "image",
            "attachment",
            "page",
            "project",
        ]) {
            "reading"
        } else if matches!(
            first,
            "running"
                | "ran"
                | "executing"
                | "executed"
                | "analyzing"
                | "analyzed"
                | "analysing"
                | "analysed"
        ) || has(&["code execution", "analysis"])
        {
            "running"
        } else if matches!(first, "using" | "used" | "calling" | "called") && t.chars().count() > 5
        {
            "toolcall"
        } else {
            return None;
        };
        Some((cat, present))
    }

    /// `Some` while a Chat reply is being generated, with the best-guess activity.
    pub fn classify(nodes: &[Node]) -> Option<Activity> {
        let generating = nodes
            .iter()
            .any(|n| is_button(&n.role) && is_stop_label(&n.text));
        if !generating {
            return None;
        }
        // Newest first (BFS order is a decent proxy for document order); in-progress wording wins
        // over past-tense headers left over from earlier turns.
        let mut best_past: Option<(&'static str, &str)> = None;
        for n in nodes.iter().rev() {
            if !is_label_like(&n.role) || is_button(&n.role) && is_stop_label(&n.text) {
                continue;
            }
            if let Some((cat, present)) = tool_category(&n.text) {
                if present {
                    return Some(Activity {
                        state: cat,
                        detail: Some(n.text.trim().to_string()),
                    });
                }
                if best_past.is_none() {
                    best_past = Some((cat, n.text.trim()));
                }
            }
        }
        match best_past {
            Some((cat, text)) => Some(Activity {
                state: cat,
                detail: Some(text.to_string()),
            }),
            None => Some(Activity {
                state: "thinking",
                detail: None,
            }),
        }
    }

    const HEARTBEAT: Duration = Duration::from_secs(8);
    const END_POLLS: u8 = 2;

    fn idleish(state: &str) -> bool {
        matches!(state, "idle" | "review" | "error" | "sleeping")
    }

    /// Decides when to emit, given each poll's classification and the pet's current state.
    #[derive(Default)]
    pub struct Machine {
        pub generating: bool,
        non_gen: u8,
        last: Option<(&'static str, Option<String>, Instant)>,
    }

    pub type Emit = (&'static str, Option<String>);

    impl Machine {
        pub fn step(
            &mut self,
            now: Instant,
            act: Option<&Activity>,
            cur_source: &str,
            cur_state: &str,
        ) -> Option<Emit> {
            match act {
                Some(a) => {
                    self.non_gen = 0;
                    if !self.generating {
                        self.generating = true;
                        self.last = None;
                    }
                    let ours = cur_source == "chat";
                    if !ours && !idleish(cur_state) {
                        return None; // hooks (or the user) are driving an active state
                    }
                    let fresh = match &self.last {
                        None => true,
                        Some((s, d, at)) => {
                            *s != a.state
                                || *d != a.detail
                                || now.duration_since(*at) >= HEARTBEAT
                                || (ours && cur_state != a.state)
                        }
                    };
                    if !fresh {
                        return None;
                    }
                    self.last = Some((a.state, a.detail.clone(), now));
                    Some((a.state, a.detail.clone()))
                }
                None => {
                    if !self.generating {
                        return None;
                    }
                    self.non_gen += 1;
                    if self.non_gen < END_POLLS {
                        return None;
                    }
                    self.generating = false;
                    self.non_gen = 0;
                    self.last = None;
                    if cur_source == "chat" && !idleish(cur_state) && cur_state != "attention" {
                        Some(("review", None))
                    } else {
                        None
                    }
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn n(role: &str, text: &str) -> Node {
            Node {
                role: role.into(),
                text: text.into(),
            }
        }
        fn act(nodes: &[Node]) -> Option<(&'static str, Option<String>)> {
            classify(nodes).map(|a| (a.state, a.detail))
        }
        fn gen(extra: &[Node]) -> Vec<Node> {
            let mut v = vec![n("AXButton", "Stop response")];
            v.extend_from_slice(extra);
            v
        }

        #[test]
        fn not_generating_without_stop_button() {
            assert!(classify(&[]).is_none());
            assert!(
                classify(&[n("AXButton", "Send message"), n("AXStaticText", "Hello")]).is_none()
            );
        }

        #[test]
        fn stop_label_shapes() {
            for l in [
                "Stop",
                "stop response",
                "Stop generating",
                "Stop streaming",
                "Stop response Stop response",
                "Stop.",
            ] {
                assert!(classify(&[n("AXButton", l)]).is_some(), "{l}");
            }
            for l in ["Stopwatch", "Stops here", "Please stop", "Stopping soon"] {
                assert!(classify(&[n("AXButton", l)]).is_none(), "{l}");
            }
            assert!(classify(&[n("button", "Stop response")]).is_some());
            assert!(classify(&[n("AXMenuButton", "Stop")]).is_some());
        }

        #[test]
        fn stop_in_message_text_does_not_count() {
            assert!(classify(&[n("AXStaticText", "Stop response")]).is_none());
            assert!(classify(&[n("AXTextArea", "Stop generating")]).is_none());
            assert!(classify(&[n("AXStaticText", "You should stop")]).is_none());
            assert!(classify(&[n("AXGroup", "Stop")]).is_none());
        }

        #[test]
        fn default_thinking() {
            assert_eq!(
                act(&gen(&[n("AXStaticText", "Sure, here is an answer.")])),
                Some(("thinking", None))
            );
        }

        #[test]
        fn categories() {
            let cases = [
                ("Searching the web", "browsing"),
                ("Used web search", "browsing"),
                ("Fetching https://example.com", "browsing"),
                ("Running code", "running"),
                ("Analyzing data", "running"),
                ("Ran analysis", "running"),
                ("Creating file report.md", "coding"),
                ("Editing artifact", "coding"),
                ("Reading file notes.txt", "reading"),
                ("Viewing document", "reading"),
                ("Searching project knowledge", "searching"),
                ("Using Google Drive", "toolcall"),
                ("Calling tool foo", "toolcall"),
                ("Used Notion integration", "toolcall"),
            ];
            for (text, want) in cases {
                for role in ["AXStaticText", "AXButton", "AXGroup"] {
                    let got = act(&gen(&[n(role, text)]));
                    assert_eq!(got.as_ref().map(|g| g.0), Some(want), "{text} / {role}");
                    assert_eq!(got.unwrap().1.as_deref(), Some(text));
                }
            }
        }

        #[test]
        fn ignores_long_or_unrelated_text() {
            let long = format!("Searching the web {}", "x".repeat(100));
            assert_eq!(
                act(&gen(&[n("AXStaticText", &long)])),
                Some(("thinking", None))
            );
            assert_eq!(
                act(&gen(&[n("AXStaticText", "Reading list ideas")])),
                Some(("thinking", None))
            );
            assert_eq!(
                act(&gen(&[n("AXTextArea", "Running code")])),
                Some(("thinking", None))
            );
        }

        #[test]
        fn newest_and_present_tense_win() {
            let nodes = gen(&[
                n("AXStaticText", "Running code"),
                n("AXStaticText", "Searching the web"),
            ]);
            assert_eq!(act(&nodes).unwrap().0, "browsing");
            let nodes = gen(&[
                n("AXStaticText", "Searching the web"),
                n("AXStaticText", "Running code"),
            ]);
            assert_eq!(act(&nodes).unwrap().0, "running");
            // stale past-tense header from an old turn loses to an in-progress one
            let nodes = gen(&[
                n("AXStaticText", "Running code"),
                n("AXStaticText", "Used web search"),
            ]);
            assert_eq!(act(&nodes).unwrap().0, "running");
        }

        // ---- state machine ----
        fn a(state: &'static str) -> Activity {
            Activity {
                state,
                detail: None,
            }
        }

        #[test]
        fn start_from_idle_then_heartbeat() {
            let mut m = Machine::default();
            let t = Instant::now();
            assert_eq!(
                m.step(t, Some(&a("thinking")), "none", "idle"),
                Some(("thinking", None))
            );
            let s = |ms| t + Duration::from_millis(ms);
            assert_eq!(
                m.step(s(700), Some(&a("thinking")), "chat", "thinking"),
                None
            );
            assert_eq!(
                m.step(s(1400), Some(&a("browsing")), "chat", "thinking"),
                Some(("browsing", None))
            );
            assert_eq!(
                m.step(s(2100), Some(&a("browsing")), "chat", "browsing"),
                None
            );
            assert_eq!(
                m.step(s(9500), Some(&a("browsing")), "chat", "browsing"),
                Some(("browsing", None))
            );
        }

        #[test]
        fn does_not_override_hooks() {
            let mut m = Machine::default();
            let t = Instant::now();
            assert_eq!(m.step(t, Some(&a("thinking")), "code", "coding"), None);
            assert_eq!(m.step(t, Some(&a("thinking")), "code", "attention"), None);
            // ...and no review at the end since source is not chat
            assert_eq!(m.step(t, None, "code", "coding"), None);
            assert_eq!(m.step(t, None, "code", "coding"), None);
            assert!(!m.generating);
        }

        #[test]
        fn takes_over_from_review_and_error() {
            for st in ["review", "error", "idle"] {
                let mut m = Machine::default();
                assert!(
                    m.step(Instant::now(), Some(&a("thinking")), "code", st)
                        .is_some(),
                    "{st}"
                );
            }
        }

        #[test]
        fn review_after_two_misses_only_when_chat_active() {
            let mut m = Machine::default();
            let t = Instant::now();
            m.step(t, Some(&a("thinking")), "none", "idle");
            assert_eq!(m.step(t, None, "chat", "thinking"), None);
            assert_eq!(m.step(t, None, "chat", "thinking"), Some(("review", None)));
            assert_eq!(m.step(t, None, "chat", "review"), None);

            // a blip does not end the generation
            let mut m = Machine::default();
            m.step(t, Some(&a("thinking")), "none", "idle");
            assert_eq!(m.step(t, None, "chat", "thinking"), None);
            assert_eq!(m.step(t, Some(&a("thinking")), "chat", "thinking"), None);
            assert_eq!(m.step(t, None, "chat", "thinking"), None);
            assert!(m.generating);

            // pet already idle (timed out): nothing to emit
            let mut m = Machine::default();
            m.step(t, Some(&a("thinking")), "none", "idle");
            m.step(t, None, "chat", "idle");
            assert_eq!(m.step(t, None, "chat", "idle"), None);

            // hooks took over meanwhile
            let mut m = Machine::default();
            m.step(t, Some(&a("thinking")), "none", "idle");
            m.step(t, None, "code", "coding");
            assert_eq!(m.step(t, None, "code", "coding"), None);
        }

        #[test]
        fn silent_when_never_generating() {
            let mut m = Machine::default();
            for _ in 0..5 {
                assert_eq!(m.step(Instant::now(), None, "chat", "thinking"), None);
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::logic::{classify, Machine, Node};
    use core_foundation::array::CFArray;
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::boolean::CFBoolean;
    use core_foundation::dictionary::CFDictionary;
    use core_foundation::string::CFString;
    use core_foundation_sys::array::{
        CFArrayGetCount, CFArrayGetTypeID, CFArrayGetValueAtIndex, CFArrayRef,
    };
    use core_foundation_sys::base::{CFGetTypeID, CFTypeID, CFTypeRef};
    use core_foundation_sys::dictionary::CFDictionaryRef;
    use core_foundation_sys::string::{CFStringGetTypeID, CFStringRef};
    use std::collections::{BTreeMap, VecDeque};
    use std::ffi::c_void;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::time::{Duration, Instant};
    use tauri::AppHandle;

    // ---- FFI surface (the only unsafe declarations in this module) ----
    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        static kAXTrustedCheckOptionPrompt: CFStringRef;
        fn AXIsProcessTrusted() -> u8;
        fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
        fn AXUIElementGetTypeID() -> CFTypeID;
        fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef; // +1 (Create rule)
        fn AXUIElementCopyAttributeValue(
            el: CFTypeRef,
            attr: CFStringRef,
            out: *mut CFTypeRef,
        ) -> i32;
        fn AXUIElementCopyMultipleAttributeValues(
            el: CFTypeRef,
            attrs: CFArrayRef,
            options: u32,
            out: *mut CFArrayRef,
        ) -> i32;
        fn AXUIElementSetAttributeValue(el: CFTypeRef, attr: CFStringRef, value: CFTypeRef) -> i32;
        fn AXUIElementSetMessagingTimeout(el: CFTypeRef, secs: f32) -> i32;
    }

    // libproc lives in libSystem, no extra link flags needed.
    extern "C" {
        fn proc_listallpids(buffer: *mut c_void, buffersize: i32) -> i32;
        fn proc_pidpath(pid: i32, buffer: *mut c_void, buffersize: u32) -> i32;
    }

    const AX_ERR_INVALID_ELEMENT: i32 = -25202;
    const AX_ERR_API_DISABLED: i32 = -25211;

    const MAX_NODES: usize = 3000;
    const MAX_DEPTH: usize = 40;
    const MAX_WALK: Duration = Duration::from_millis(150);
    const POLL: Duration = Duration::from_millis(700);
    const RESCAN: Duration = Duration::from_secs(5);
    const UNTRUSTED_POLL: Duration = Duration::from_secs(10);
    const MIN_TREE: usize = 15;
    const CLAUDE_EXE_SUFFIX: &str = "/Claude.app/Contents/MacOS/Claude";

    // ---- thin safe wrappers ----
    fn is_trusted() -> bool {
        unsafe { AXIsProcessTrusted() != 0 }
    }

    pub fn trusted() -> bool {
        is_trusted()
    }

    /// Shows the macOS Accessibility prompt (once per call) and returns the current trust.
    pub fn trusted_with_prompt() -> bool {
        unsafe {
            let key = CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt);
            let dict = CFDictionary::from_CFType_pairs(&[(
                key.as_CFType(),
                CFBoolean::true_value().as_CFType(),
            )]);
            AXIsProcessTrustedWithOptions(dict.as_concrete_TypeRef()) != 0
        }
    }

    /// pid of the running Claude Desktop app (main process), via libproc (no subprocess).
    fn find_claude_pid() -> Option<i32> {
        let mut pids = vec![0i32; 8192];
        let n = unsafe { proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * 4) as i32) };
        if n <= 0 {
            return None;
        }
        let n = (n as usize).min(pids.len());
        let mut buf = vec![0u8; 4096];
        for &pid in &pids[..n] {
            if pid <= 0 {
                continue;
            }
            let len = unsafe { proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
            if len > 0
                && std::str::from_utf8(&buf[..len as usize])
                    .is_ok_and(|p| p.ends_with(CLAUDE_EXE_SUFFIX))
            {
                return Some(pid);
            }
        }
        None
    }

    fn copy_attr(el: &CFType, name: &CFString) -> Result<CFType, i32> {
        let mut out: CFTypeRef = std::ptr::null();
        let err = unsafe {
            AXUIElementCopyAttributeValue(el.as_CFTypeRef(), name.as_concrete_TypeRef(), &mut out)
        };
        if err != 0 {
            return Err(err);
        }
        if out.is_null() {
            return Err(-1);
        }
        // Copy rule: we own +1.
        Ok(unsafe { CFType::wrap_under_create_rule(out) })
    }

    fn set_attr_true(el: &CFType, name: &str) {
        let k = CFString::new(name);
        let v = CFBoolean::true_value();
        unsafe {
            AXUIElementSetAttributeValue(
                el.as_CFTypeRef(),
                k.as_concrete_TypeRef(),
                v.as_CFTypeRef(),
            )
        };
    }

    /// Retained children of a CFArray-typed value that are AXUIElements.
    fn element_items(arr: CFTypeRef) -> Vec<CFType> {
        let mut out = Vec::new();
        unsafe {
            if arr.is_null() || CFGetTypeID(arr) != CFArrayGetTypeID() {
                return out;
            }
            let a = arr as CFArrayRef;
            let ax_ty = AXUIElementGetTypeID();
            for i in 0..CFArrayGetCount(a) {
                let p = CFArrayGetValueAtIndex(a, i); // borrowed
                if !p.is_null() && CFGetTypeID(p) == ax_ty {
                    out.push(CFType::wrap_under_get_rule(p)); // retains
                }
            }
        }
        out
    }

    /// String content of a borrowed CFTypeRef if it is a CFString, truncated.
    fn str_of(p: CFTypeRef) -> Option<String> {
        unsafe {
            if p.is_null() || CFGetTypeID(p) != CFStringGetTypeID() {
                return None;
            }
            let s = CFString::wrap_under_get_rule(p as CFStringRef).to_string();
            Some(s.chars().take(200).collect())
        }
    }

    struct Walk {
        nodes: Vec<Node>,
        hist: BTreeMap<String, u32>,
        /// First hard error seen on the root (e.g. invalid element).
        root_err: Option<i32>,
    }

    /// BFS over the app's windows. One IPC round trip per node via CopyMultipleAttributeValues.
    fn walk(app: &CFType, attrs: &CFArray<CFString>, want_hist: bool) -> Walk {
        let mut w = Walk {
            nodes: Vec::new(),
            hist: BTreeMap::new(),
            root_err: None,
        };
        let start = Instant::now();
        let mut queue: VecDeque<(CFType, usize)> = VecDeque::new();
        match copy_attr(app, &CFString::new("AXWindows")) {
            Ok(v) => queue.extend(element_items(v.as_CFTypeRef()).into_iter().map(|e| (e, 0))),
            Err(e) => w.root_err = Some(e),
        }
        while let Some((el, depth)) = queue.pop_front() {
            if w.nodes.len() >= MAX_NODES || start.elapsed() > MAX_WALK {
                break;
            }
            let mut out: CFArrayRef = std::ptr::null();
            let err = unsafe {
                AXUIElementCopyMultipleAttributeValues(
                    el.as_CFTypeRef(),
                    attrs.as_concrete_TypeRef(),
                    0,
                    &mut out,
                )
            };
            if err != 0 || out.is_null() {
                continue;
            }
            // Own the result array (+1) so it is released on every path.
            let res = unsafe { CFType::wrap_under_create_rule(out as CFTypeRef) };
            let arr = res.as_CFTypeRef() as CFArrayRef;
            // Order: AXRole, AXTitle, AXDescription, AXValue, AXHelp, AXChildren
            if unsafe { CFArrayGetCount(arr) } < 6 {
                continue;
            }
            let get = |i| unsafe { CFArrayGetValueAtIndex(arr, i) };
            let role = str_of(get(0)).unwrap_or_default();
            let mut text = String::new();
            for i in 1..5 {
                if let Some(s) = str_of(get(i)) {
                    if !s.is_empty() {
                        if !text.is_empty() {
                            text.push(' ');
                        }
                        text.push_str(&s);
                    }
                }
            }
            if want_hist {
                *w.hist.entry(role.clone()).or_insert(0) += 1;
            }
            if depth < MAX_DEPTH {
                queue.extend(element_items(get(5)).into_iter().map(|c| (c, depth + 1)));
            }
            w.nodes.push(Node { role, text });
        }
        w
    }

    struct Poller {
        app: AppHandle,
        debug: bool,
        trust: Option<bool>,
        target: Option<(i32, CFType)>,
        last_scan: Option<Instant>,
        last_assert: Option<Instant>,
        attrs: CFArray<CFString>,
        machine: Machine,
        last_dbg: Instant,
        walks: u32,
    }

    impl Poller {
        fn new(app: AppHandle) -> Self {
            let names: Vec<CFString> = [
                "AXRole",
                "AXTitle",
                "AXDescription",
                "AXValue",
                "AXHelp",
                "AXChildren",
            ]
            .iter()
            .map(|s| CFString::new(s))
            .collect();
            Poller {
                app,
                debug: std::env::var("EMBER_AX_DEBUG").is_ok_and(|v| v == "1"),
                trust: None,
                target: None,
                last_scan: None,
                last_assert: None,
                attrs: CFArray::from_CFTypes(&names),
                machine: Machine::default(),
                last_dbg: Instant::now(),
                walks: 0,
            }
        }

        fn reset(&mut self) {
            self.target = None;
            self.last_scan = None;
            self.machine = Machine::default();
        }

        fn assert_accessibility(&mut self, enhanced: bool) {
            if let Some((_, el)) = &self.target {
                set_attr_true(el, "AXManualAccessibility");
                if enhanced {
                    set_attr_true(el, "AXEnhancedUserInterface");
                }
                self.last_assert = Some(Instant::now());
            }
        }

        /// One poll; returns how long to sleep before the next.
        fn tick(&mut self) -> Duration {
            // The permission prompt is shown by the Setup window (`request_prompt`),
            // never automatically.
            let trusted = is_trusted();
            if self.trust != Some(trusted) {
                if trusted {
                    if self.trust.is_some() {
                        eprintln!("[ember] accessibility granted; Claude Chat detection active");
                    }
                } else {
                    eprintln!("[ember] accessibility not granted; enable ember in System Settings > Privacy & Security > Accessibility (checking every 10s)");
                }
                self.trust = Some(trusted);
            }
            if !trusted {
                self.reset();
                return UNTRUSTED_POLL;
            }

            // Locate the Claude process (cheap libproc scan, every ~5s).
            if self.target.is_none() || self.last_scan.is_none_or(|t| t.elapsed() >= RESCAN) {
                self.last_scan = Some(Instant::now());
                let pid = find_claude_pid();
                match (pid, self.target.as_ref().map(|t| t.0)) {
                    (None, _) => {
                        if self.target.is_some() && self.debug {
                            eprintln!("[ember] ax: Claude app exited");
                        }
                        self.target = None;
                        self.machine = Machine::default();
                        return RESCAN;
                    }
                    (Some(p), old) if Some(p) != old => {
                        let raw = unsafe { AXUIElementCreateApplication(p) };
                        if raw.is_null() {
                            return RESCAN;
                        }
                        let el = unsafe { CFType::wrap_under_create_rule(raw) };
                        unsafe { AXUIElementSetMessagingTimeout(el.as_CFTypeRef(), 0.25) };
                        self.target = Some((p, el));
                        self.machine = Machine::default();
                        self.assert_accessibility(false);
                        if self.debug {
                            eprintln!("[ember] ax: attached to Claude pid {p}");
                        }
                    }
                    _ => {}
                }
            }

            let Some((_, el)) = &self.target else {
                return RESCAN;
            };
            let w = walk(el, &self.attrs, self.debug);
            match w.root_err {
                Some(AX_ERR_INVALID_ELEMENT) => {
                    self.reset();
                    return RESCAN;
                }
                Some(AX_ERR_API_DISABLED) => {
                    self.trust = None;
                    return UNTRUSTED_POLL;
                }
                _ => {}
            }
            if w.nodes.len() < MIN_TREE {
                // Web AX tree not built (or window hidden): re-assert, at most every 5s.
                if self.last_assert.is_none_or(|t| t.elapsed() >= RESCAN) {
                    self.assert_accessibility(true);
                }
            }
            self.walks += 1;
            if self.debug && self.last_dbg.elapsed() >= Duration::from_secs(10) {
                self.last_dbg = Instant::now();
                eprintln!(
                    "[ember] ax: walked {} nodes, roles {:?}",
                    w.nodes.len(),
                    w.hist
                );
            }
            if w.nodes.is_empty() {
                return POLL; // no evidence either way; do not count as "not generating"
            }

            let act = classify(&w.nodes);
            drop(w);
            let cur = crate::state::current(&self.app);
            let was = self.machine.generating;
            let emit = self
                .machine
                .step(Instant::now(), act.as_ref(), &cur.source, &cur.state);
            if self.debug && was != self.machine.generating {
                eprintln!(
                    "[ember] ax: generating {} -> {}",
                    was, self.machine.generating
                );
            }
            if let Some((state, detail)) = emit {
                crate::state::apply(&self.app, "chat", state, detail);
            }
            POLL
        }
    }

    pub fn spawn(app: AppHandle) {
        let _ = std::thread::Builder::new()
            .name("chat-ax".into())
            .spawn(move || {
                let mut p = Poller::new(app);
                loop {
                    let sleep = match catch_unwind(AssertUnwindSafe(|| p.tick())) {
                        Ok(d) => d,
                        Err(_) => {
                            p.reset();
                            RESCAN
                        }
                    };
                    std::thread::sleep(sleep);
                }
            });
    }
}

#[cfg(target_os = "macos")]
pub fn spawn(app: AppHandle) {
    imp::spawn(app);
}

#[cfg(not(target_os = "macos"))]
pub fn spawn(_app: AppHandle) {}

/// Is Accessibility granted? (`None` = not applicable on this platform.)
#[cfg(target_os = "macos")]
pub fn is_trusted() -> Option<bool> {
    Some(imp::trusted())
}
#[cfg(not(target_os = "macos"))]
pub fn is_trusted() -> Option<bool> {
    None
}

/// Trigger the system Accessibility prompt.
#[cfg(target_os = "macos")]
pub fn request_prompt() {
    imp::trusted_with_prompt();
}
#[cfg(not(target_os = "macos"))]
pub fn request_prompt() {}
