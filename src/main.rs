//! Occam: a small game booster for Windows: game library, boost toggles, auto-boost.
#![windows_subsystem = "windows"] // no console window behind the GUI
mod update;

use eframe::egui::{self, vec2, Align, Align2, Color32, FontId, Layout, RichText, Sense, Stroke, TextEdit};
use std::{
    env, fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::Ordering::Relaxed,
        mpsc::{self, RecvTimeoutError},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

const HIGH_PERF: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"; // built-in "High performance" plan
const NO_WINDOW: u32 = 0x0800_0000; // CREATE_NO_WINDOW: no console flash for powercfg/taskkill
const GREEN: Color32 = Color32::from_rgb(0x3d, 0xdc, 0x5a);
const SIDEBAR: Color32 = Color32::from_rgb(0x0c, 0x0c, 0x0e);
const BG: Color32 = Color32::from_rgb(0x16, 0x16, 0x1a);
const TILE: Color32 = Color32::from_rgb(0x26, 0x26, 0x2c);
const ORANGE: Color32 = Color32::from_rgb(0xf0, 0x9a, 0x2a);

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn CloseHandle(h: isize) -> i32;
    fn K32EnumProcesses(pids: *mut u32, cb: u32, needed: *mut u32) -> i32;
    fn QueryFullProcessImageNameW(h: isize, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
    fn SetThreadExecutionState(flags: u32) -> u32;
    fn GlobalMemoryStatusEx(m: *mut MemStatus) -> i32;
    fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    fn GetDiskFreeSpaceExW(path: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    fn GetTickCount64() -> u64;
    fn K32GetProcessMemoryInfo(h: isize, pmc: *mut MemCounters, cb: u32) -> i32;
    fn GetProcessIoCounters(h: isize, io: *mut u64) -> i32;
}

#[repr(C)]
struct MemStatus {
    len: u32,
    load: u32,
    total_phys: u64,
    avail_phys: u64,
    rest: [u64; 5],
}

#[repr(C)]
struct MemCounters {
    cb: u32,
    page_faults: u32,
    peak_ws: usize,
    ws: usize, // working set = RAM the process is using now
    rest: [usize; 6],
}
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> isize;
    fn GetPriorityClass(h: isize) -> u32;
    fn SetPriorityClass(h: isize, class: u32) -> i32;
}
#[link(name = "user32")]
extern "system" {
    fn SystemParametersInfoW(action: u32, param: u32, pv: *mut [u32; 2], win_ini: u32) -> i32;
    fn FindWindowW(class: *const u16, title: *const u16) -> isize;
    fn GetWindowLongPtrW(hwnd: isize, index: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: isize, index: i32, value: isize) -> isize;
    fn SetLayeredWindowAttributes(hwnd: isize, key: u32, alpha: u8, flags: u32) -> i32;
    fn RegisterHotKey(hwnd: isize, id: i32, modifiers: u32, key: u32) -> i32;
    fn GetMessageW(msg: *mut Msg, hwnd: isize, min: u32, max: u32) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn RegisterClassW(class: *const WndClass) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: isize, menu: isize, inst: isize, param: *const u8) -> isize;
    fn DefWindowProcW(hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn ChangeWindowMessageFilterEx(hwnd: isize, msg: u32, action: u32, info: *mut u8) -> i32;
    fn LoadImageW(inst: isize, name: *const u16, kind: u32, cx: i32, cy: i32, flags: u32) -> isize;
    fn GetSystemMetrics(index: i32) -> i32;
    fn CreatePopupMenu() -> isize;
    fn AppendMenuW(menu: isize, flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenu(menu: isize, flags: u32, x: i32, y: i32, reserved: i32, hwnd: isize, rect: *const u8) -> i32;
    fn DestroyMenu(menu: isize) -> i32;
    fn SetForegroundWindow(hwnd: isize) -> i32;
    fn AllowSetForegroundWindow(pid: u32) -> i32;
    fn SetWindowPos(hwnd: isize, after: isize, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    fn GetShellWindow() -> isize;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn GetCursorPos(pt: *mut [i32; 2]) -> i32;
    fn PostMessageW(hwnd: isize, msg: u32, wp: usize, lp: isize) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(op: u32, data: *const NotifyIconData) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> isize;
    fn CreateMutexW(security: *const u8, own: i32, name: *const u16) -> isize;
    fn WaitForSingleObject(h: isize, ms: u32) -> u32;
}

#[repr(C)]
struct WndClass {
    style: u32,
    wndproc: extern "system" fn(isize, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: isize,
    icon: isize,
    cursor: isize,
    background: isize,
    menu_name: *const u16,
    class_name: *const u16,
}

#[repr(C)]
struct NotifyIconData {
    size: u32,
    hwnd: isize,
    id: u32,
    flags: u32,
    callback: u32,
    icon: isize,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: [u32; 4],
    balloon_icon: isize,
}

const WM_TRAY: u32 = 0x8001; // WM_APP + 1: clicks on the tray icon
static TRAY: std::sync::OnceLock<(Arc<Shared>, mpsc::Sender<Cmd>)> = std::sync::OnceLock::new();
static TRAY_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
static TASKBAR_CREATED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Adds (op 0, NIM_ADD) or removes (op 2, NIM_DELETE) Occam's tray icon. False if Windows refused.
fn tray_icon(hwnd: isize, op: u32) -> bool {
    let mut d: NotifyIconData = unsafe { std::mem::zeroed() };
    d.size = std::mem::size_of::<NotifyIconData>() as u32;
    d.hwnd = hwnd;
    d.id = 1;
    d.flags = 0x1 | 0x2 | 0x4; // NIF_MESSAGE | NIF_ICON | NIF_TIP
    d.callback = WM_TRAY;
    let small = unsafe { GetSystemMetrics(49) }; // SM_CXSMICON
    d.icon = unsafe { LoadImageW(GetModuleHandleW(std::ptr::null()), 1 as _, 1, small, small, 0) }; // icon resource 1
    for (t, c) in d.tip.iter_mut().zip("Occam".encode_utf16()) {
        *t = c;
    }
    unsafe { Shell_NotifyIconW(op, &d) != 0 }
}

/// Adds the tray icon. TRAY_HWND is only set once it's really there: the window may hide only then.
fn add_tray_icon(hwnd: isize, sh: &Shared) {
    if tray_icon(hwnd, 0) {
        TRAY_HWND.store(hwnd, Relaxed);
        sh.ctx.request_repaint(); // a --tray start waits for the icon before hiding the window
    }
}

extern "system" fn tray_proc(hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize {
    if let (WM_TRAY, Some((sh, tx))) = (msg, TRAY.get()) {
        match lp as u32 & 0xFFFF {
            0x202 => sh.request(&sh.show), // WM_LBUTTONUP: open
            0x205 => tray_menu(hwnd, sh, tx), // WM_RBUTTONUP
            // From another copy started with --boost, --restore or --quit (mouse messages are all above these).
            1 => drop(tx.send(Cmd::Boost)),
            2 => drop(tx.send(Cmd::Restore)),
            3 => sh.request(&sh.quit),
            _ => {}
        }
        return 0;
    }
    if let Some((sh, _)) = TRAY.get().filter(|_| msg != 0 && msg == TASKBAR_CREATED.load(Relaxed)) {
        add_tray_icon(hwnd, sh); // Explorer (re)started: add the icon again, or a hidden Occam would be unreachable
    }
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

fn tray_menu(hwnd: isize, sh: &Shared, tx: &mpsc::Sender<Cmd>) {
    let boosted = sh.status.lock().unwrap().boosted;
    let pick = unsafe {
        let m = CreatePopupMenu();
        AppendMenuW(m, 0, 1, wide("Open Occam").as_ptr());
        AppendMenuW(m, 0, 2, wide(if boosted { "Restore" } else { "Boost now" }).as_ptr());
        AppendMenuW(m, 0x800, 0, std::ptr::null()); // MF_SEPARATOR
        AppendMenuW(m, 0, 3, wide("Quit").as_ptr());
        let mut pt = [0; 2];
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd); // without this the menu doesn't close when you click elsewhere
        let pick = TrackPopupMenu(m, 0x100 | 0x80 | 0x2, pt[0], pt[1], 0, hwnd, std::ptr::null()); // RETURNCMD | NONOTIFY | RIGHTBUTTON
        PostMessageW(hwnd, 0, 0, 0);
        DestroyMenu(m);
        pick
    };
    match pick {
        1 => sh.request(&sh.show),
        2 => drop(tx.send(if boosted { Cmd::Restore } else { Cmd::Boost })),
        3 => sh.request(&sh.quit),
        _ => {}
    }
}

#[repr(C)]
struct Msg {
    hwnd: isize,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: [i32; 2],
    private: u32,
}

/// Tray icon and global hotkeys (Ctrl+Alt+B boosts, Ctrl+Alt+R restores, even while a game has focus),
/// both served by this thread's message loop.
fn tray_and_hotkeys(sh: Arc<Shared>, tx: mpsc::Sender<Cmd>) {
    TRAY.set((sh.clone(), tx.clone())).ok();
    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        let class = wide("OccamTray");
        let wc = WndClass {
            style: 0,
            wndproc: tray_proc,
            cls_extra: 0,
            wnd_extra: 0,
            instance: inst,
            icon: 0,
            cursor: 0,
            background: 0,
            menu_name: std::ptr::null(),
            class_name: class.as_ptr(),
        };
        RegisterClassW(&wc);
        // Never shown; it receives the tray icon's clicks and owns its menu.
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, 0, 0, inst, std::ptr::null());
        let created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        TASKBAR_CREATED.store(created, Relaxed);
        // Occam runs as admin, so Windows would drop these messages from the (non-admin) taskbar.
        ChangeWindowMessageFilterEx(hwnd, created, 1, std::ptr::null_mut());
        ChangeWindowMessageFilterEx(hwnd, WM_TRAY, 1, std::ptr::null_mut());
        if hwnd != 0 {
            add_tray_icon(hwnd, &sh);
        }
    }
    const MODS: u32 = 0x1 | 0x2 | 0x4000; // MOD_ALT | MOD_CONTROL | MOD_NOREPEAT
    for (id, key) in [(1, 'B'), (2, 'R')] {
        // Registered with no window, so presses arrive in this thread's message queue.
        if unsafe { RegisterHotKey(0, id, MODS, key as u32) } == 0 {
            sh.say(format!("Hotkey Ctrl+Alt+{key} is already used by another app"));
        }
    }
    let mut msg: Msg = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, 0, 0, 0) } > 0 {
        unsafe { DispatchMessageW(&msg) }; // tray window messages; hotkeys (no window) pass through
        if msg.message == 0x0312 {
            // WM_HOTKEY; only act when it changes something, like the Boost button.
            let boosted = sh.status.lock().unwrap().boosted;
            let cmd = match msg.wparam {
                1 if !boosted => Cmd::Boost,
                2 if boosted => Cmd::Restore,
                _ => continue,
            };
            if tx.send(cmd).is_err() {
                break;
            }
        }
    }
}
#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const i32, size: u32) -> i32;
}
const TOAST_TITLE: &str = "Occam boost";
const DEFAULT_EXCLUDED: &str = "# Never treat these as games: one exe or game name per line.\n# Lossless Scaling (LSFG) runs next to a game, so it must not count as one.\nLosslessScaling.exe\n";
const HIGH_PRIORITY: u32 = 0x80;
const SKF_HOTKEYACTIVE: u32 = 0x4; // the "press Shift 5 times" Sticky Keys popup
/// Only background work that waits well. Left out on purpose: security, network, sound, graphics, sign-in, Xbox
/// (games need it) and Windows Update (stopping it halfway through an install is risky).
const DEFAULT_SERVICES: &str = "\
# Windows services to stop while boosted (service names, not display names).
# Only ones that were running get stopped, and they are started again on restore.
# Preloading and search indexing
SysMain
WSearch
# Background downloads (they carry on afterwards)
BITS
DoSvc
# Diagnostics, compatibility checks and telemetry
DiagTrack
WerSvc
PcaSvc
InventorySvc
DPS
WdiServiceHost
WdiSystemHost
diagsvc
whesvc
# Windows AI features
WSAIFabricSvc
# Printing, scanning and fax: remove these if you need them while playing
Spooler
StiSvc
Fax
# Location, maps, shortcut tracking, media sharing, remote registry
lfsvc
MapsBroker
TrkWks
WMPNetworkSvc
RemoteRegistry
";
/// Windows telemetry and error-reporting services, paused while boosted.
const TELEMETRY_SERVICES: &str = "DiagTrack\ndmwappushservice\nWerSvc\n";
#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(root: isize, key: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u16, bytes: *mut u32) -> i32;
    fn RegOpenKeyExW(root: isize, key: *const u16, opts: u32, access: u32, h: *mut isize) -> i32;
    fn RegEnumKeyExW(h: isize, i: u32, name: *mut u16, len: *mut u32, reserved: *mut u32, class: *mut u16, class_len: *mut u32, time: *mut u64) -> i32;
    fn RegCloseKey(h: isize) -> i32;
    fn OpenProcessToken(h: isize, access: u32, token: *mut isize) -> i32;
    fn LookupPrivilegeValueW(system: *const u16, name: *const u16, luid: *mut [u32; 2]) -> i32;
    fn AdjustTokenPrivileges(token: isize, disable_all: i32, new: *const TokenPrivilege, len: u32, prev: *mut u8, ret: *mut u32) -> i32;
    fn GetTokenInformation(token: isize, class: u32, info: *mut u32, len: u32, ret: *mut u32) -> i32;
    fn DuplicateTokenEx(token: isize, access: u32, attrs: *const u8, level: u32, kind: u32, new: *mut isize) -> i32;
    fn CreateProcessWithTokenW(token: isize, logon: u32, app: *const u16, cmd: *mut u16, flags: u32, env: *const u8, cwd: *const u16, si: *const [u64; 13], pi: *mut [isize; 3]) -> i32;
}
#[link(name = "ntdll")]
extern "system" {
    fn NtSetSystemInformation(class: u32, info: *mut u32, len: u32) -> i32;
    fn NtQuerySystemInformation(class: u32, info: *mut u8, len: u32, ret: *mut u32) -> i32;
}

#[repr(C)]
struct TokenPrivilege {
    count: u32,
    luid: [u32; 2],
    attrs: u32,
}

fn own_token(access: u32) -> Option<isize> {
    let mut t = 0;
    (unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut t) } != 0).then_some(t)
}

/// True only when the process really runs elevated (UAC "Run as administrator").
fn is_elevated() -> bool {
    let Some(t) = own_token(0x8) else { return false }; // TOKEN_QUERY
    let (mut elevated, mut n) = (0u32, 0u32);
    let ok = unsafe { GetTokenInformation(t, 20, &mut elevated, 4, &mut n) }; // TokenElevation
    unsafe { CloseHandle(t) };
    ok != 0 && elevated != 0
}

/// Admins hold privileges like this one, but they start switched off; a process must turn them on.
fn enable_privilege(name: &str) -> bool {
    let Some(t) = own_token(0x20 | 0x8) else { return false }; // ADJUST_PRIVILEGES | QUERY
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut tp = TokenPrivilege { count: 1, luid: [0; 2], attrs: 2 }; // SE_PRIVILEGE_ENABLED
    let ok = unsafe {
        LookupPrivilegeValueW(std::ptr::null(), wide.as_ptr(), &mut tp.luid) != 0
            && AdjustTokenPrivileges(t, 0, &tp, 0, std::ptr::null_mut(), std::ptr::null_mut()) != 0
            // AdjustTokenPrivileges "succeeds" even when the privilege isn't held: check for ERROR_NOT_ALL_ASSIGNED.
            && std::io::Error::last_os_error().raw_os_error() != Some(1300)
    };
    unsafe { CloseHandle(t) };
    ok
}

fn avail_ram() -> u64 {
    let mut m = MemStatus { len: std::mem::size_of::<MemStatus>() as u32, load: 0, total_phys: 0, avail_phys: 0, rest: [0; 5] };
    unsafe { GlobalMemoryStatusEx(&mut m) };
    m.avail_phys
}

// SystemMemoryListInformation (class 80) commands.
const EMPTY_WORKING_SETS: u32 = 2;
const PURGE_STANDBY: u32 = 4;
const GB: u64 = 1024 * 1024 * 1024;

/// (free, standby) bytes. Windows counts standby cache as "available", so only these lists show it.
fn mem_lists() -> Option<(u64, u64)> {
    // SYSTEM_MEMORY_LIST_INFORMATION: zero, free, modified, modified-no-write, bad, standby[8], repurposed[8], modified-pagefile
    let mut info = [0usize; 22];
    let status = unsafe { NtQuerySystemInformation(80, info.as_mut_ptr() as *mut u8, std::mem::size_of_val(&info) as u32, std::ptr::null_mut()) };
    let page = 4096u64;
    (status >= 0).then(|| ((info[0] + info[1]) as u64 * page, info[5..13].iter().sum::<usize>() as u64 * page))
}

/// ISLC-style rule: purge only when free memory is low and there is real cache to reclaim.
fn should_purge(free: u64, standby: u64) -> bool {
    free < 4 * GB && standby > GB
}

/// Runs memory-list commands (what RAMMap / ISLC do). Returns how much memory became available.
fn clear_ram(cmds: &[u32]) -> Result<u64, String> {
    if !enable_privilege("SeProfileSingleProcessPrivilege") || !enable_privilege("SeIncreaseQuotaPrivilege") {
        return Err("needs admin".into());
    }
    let before = avail_ram();
    for &cmd in cmds {
        let mut cmd = cmd;
        let status = unsafe { NtSetSystemInformation(80, &mut cmd, 4) };
        if status < 0 {
            return Err(format!("Windows refused (NTSTATUS 0x{:08x})", status as u32));
        }
    }
    Ok(avail_ram().saturating_sub(before))
}

// ---------- shared state ----------

#[derive(Clone)]
enum Launch {
    Steam(String),
    Exe { exe: String, args: String, cwd: String },
}

#[derive(Clone)]
struct Game {
    name: String,
    dir: String, // lowercase install folder ending in '\' (or one exe's path); a process under it means the game is running
    cover: Option<String>,
    launch: Launch,
}

#[derive(Clone, Copy, PartialEq)]
struct Settings {
    power: bool,
    close_apps: bool,
    clear_ram: bool,
    awake: bool,
    auto: bool,
    priority: bool,
    sticky: bool,
    services: bool,
    telemetry: bool,
    start_window: bool, // started with Windows: open the window instead of staying in the tray
    start_boost: bool,  // started with Windows: boost right away
    start_delay: u64,   // started with Windows: seconds to wait first
    quit_on_close: bool,
}

impl Settings {
    fn load() -> Self {
        Self::parse(&fs::read_to_string(dir().join("settings.txt")).unwrap_or_default())
    }
    fn parse(s: &str) -> Self {
        let get = |k: &str| s.lines().filter_map(|l| l.split_once('=')).find(|(key, _)| key.trim() == k).map(|(_, v)| v.trim());
        let on = |k: &str| get(k) != Some("0"); // on unless turned off
        let opted_in = |k: &str| get(k) == Some("1");
        Settings {
            power: on("power"),
            close_apps: on("close_apps"),
            clear_ram: on("clear_ram"),
            awake: on("awake"),
            auto: on("auto"),
            priority: on("priority"),
            sticky: on("sticky"),
            services: opted_in("services"), // opt-in: stopping services is the riskiest toggle
            telemetry: on("telemetry"),
            start_window: opted_in("start_window"),
            start_boost: opted_in("start_boost"),
            start_delay: get("start_delay").and_then(|v| v.parse().ok()).unwrap_or(0).min(600),
            quit_on_close: opted_in("quit_on_close"),
        }
    }
    fn text(&self) -> String {
        let b = |v: bool| v as u8;
        format!(
            "power={}\nclose_apps={}\nclear_ram={}\nawake={}\nauto={}\npriority={}\nsticky={}\nservices={}\ntelemetry={}\nstart_window={}\nstart_boost={}\nstart_delay={}\nquit_on_close={}\n",
            b(self.power), b(self.close_apps), b(self.clear_ram), b(self.awake), b(self.auto),
            b(self.priority), b(self.sticky), b(self.services), b(self.telemetry),
            b(self.start_window), b(self.start_boost), self.start_delay, b(self.quit_on_close)
        )
    }
    fn save(&self) -> std::io::Result<()> {
        fs::write(dir().join("settings.txt"), self.text())
    }
}

#[derive(Default, Clone)]
struct Status {
    boosted: bool,
    game: Option<String>,
    since: Option<std::time::Instant>,
}

#[derive(Default, Clone)]
struct Diag {
    cpu_name: String,
    gpu: String,
    os: String,
    threads: usize,
    game_mode_off: bool,
    cpu: f32, // percent
    mem_used: u64,
    mem_total: u64,
    disk_free: u64,
    disk_total: u64,
    uptime_s: u64,
    plan: String,
    top: Vec<(String, u64)>,
    writers: Vec<(String, u64)>, // bytes per second
}

#[derive(Default)]
struct Update {
    busy: bool,
    text: String,
    found: Option<update::Release>, // shown in a window until the user answers
}

struct Shared {
    diag: Mutex<Diag>,
    diag_visible: std::sync::atomic::AtomicBool,
    log: Mutex<String>,
    status: Mutex<Status>,
    settings: Mutex<Settings>,
    games: Mutex<Vec<Game>>,
    raised: Mutex<Vec<(u32, u32)>>, // (pid, priority before) of game processes set to High
    toast: Mutex<Option<(bool, std::time::Instant, Option<String>)>>, // (boost on?, when, how long it was on) for the on-screen popup
    show: std::sync::atomic::AtomicBool, // tray asked to open the window
    quit: std::sync::atomic::AtomicBool, // tray asked to quit
    worker_done: std::sync::atomic::AtomicBool, // worker finished any boost in progress and restored
    update: Mutex<Update>,
    ctx: egui::Context,
}

impl Shared {
    /// Sets a flag for the UI thread and wakes it (it also runs while the window is hidden).
    fn request(&self, flag: &std::sync::atomic::AtomicBool) {
        flag.store(true, Relaxed);
        self.ctx.request_repaint();
    }

    /// Runs a check or an install and shows how it went. Not from the UI thread: it downloads.
    fn update_job(&self, job: impl FnOnce() -> Result<Option<update::Release>, String>, nothing: &str) {
        {
            let mut u = self.update.lock().unwrap();
            if std::mem::replace(&mut u.busy, true) {
                return;
            }
            u.text.clear();
        }
        self.ctx.request_repaint();
        let result = job();
        let mut u = self.update.lock().unwrap();
        u.busy = false;
        match result {
            Ok(Some(r)) => u.found = Some(r),
            Ok(None) => u.text = nothing.into(),
            Err(e) => u.text = e,
        }
        self.ctx.request_repaint();
    }

    fn say(&self, s: impl AsRef<str>) {
        let mut l = self.log.lock().unwrap();
        l.push_str(s.as_ref());
        l.push('\n');
        if l.len() > 20_000 {
            // Occam can run for weeks: keep only the newer half, from a line start.
            let cut = l.bytes().skip(10_000).position(|b| b == b'\n').map_or(0, |i| 10_000 + i + 1);
            l.drain(..cut);
        }
        self.ctx.request_repaint();
    }
}

enum Cmd {
    Boost,
    Restore,
    Play(Game),
    Quit, // restore if boosted, then stop (no more auto-boosting while the app closes)
}

// ---------- worker: does all boosting, watches for games ----------

/// Long enough for launchers and updates; a game that starts later still gets auto-boosted.
const GAME_START_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Install folders of the library games that are running.
fn running_dirs(games: &[Game], paths: &[String]) -> Vec<String> {
    games.iter().filter(|g| paths.iter().any(|p| p.starts_with(&g.dir))).map(|g| g.dir.clone()).collect()
}

/// True if a boost's saved state is still on disk, i.e. something hasn't been put back.
fn unrestored() -> bool {
    ["previous_scheme.txt", "stopped_services.txt", "sticky_keys.txt"].iter().any(|f| dir().join(f).exists())
}

fn worker(sh: Arc<Shared>, rx: mpsc::Receiver<Cmd>) {
    let mut watching: Option<(String, bool, std::time::Instant)> = None; // (game dir, seen running yet, since)
    let mut skip: Vec<String> = vec![]; // games running when the user restored by hand: don't auto-boost them again
    let mut last_purge = std::time::Instant::now();
    let mut last_scan = std::time::Instant::now();
    loop {
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Cmd::Boost) => {
                // Already boosted if this was pressed while an auto-boost was starting: keep watching that game.
                if !sh.status.lock().unwrap().boosted {
                    boost(&sh, None);
                    watching = None;
                }
            }
            Ok(Cmd::Restore) => {
                if sh.status.lock().unwrap().boosted {
                    restore(&sh);
                    watching = None;
                    skip = running_dirs(&sh.games.lock().unwrap(), &process_paths());
                } else if unrestored() {
                    restore(&sh); // left over from a crash
                }
            }
            Ok(Cmd::Quit) => {
                if sh.status.lock().unwrap().boosted {
                    restore(&sh);
                }
                sh.worker_done.store(true, Relaxed);
                break;
            }
            Ok(Cmd::Play(g)) => {
                let boosted_here = !sh.status.lock().unwrap().boosted;
                if boosted_here {
                    boost(&sh, Some(&g.name));
                }
                sh.say(format!("Launching {} ...", g.name));
                match launch(&g) {
                    Ok(()) => watching = Some((g.dir, false, std::time::Instant::now())),
                    Err(e) => {
                        sh.say(format!("Could not launch: {e}"));
                        if boosted_here {
                            restore(&sh);
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                // While boosted: keep free memory up by purging only the standby cache, never the game's memory.
                let keep_free = sh.status.lock().unwrap().boosted && sh.settings.lock().unwrap().clear_ram;
                if keep_free && last_purge.elapsed() > Duration::from_secs(10) {
                    if let Some((free, standby)) = mem_lists().filter(|&(f, s)| should_purge(f, s)) {
                        last_purge = std::time::Instant::now();
                        if clear_ram(&[PURGE_STANDBY]).is_ok() {
                            sh.say(format!("Free memory low ({}): purged {} standby cache", gb(free), gb(standby)));
                        }
                    }
                }
                // Games installed or moved since Occam started must be noticed too. Not while playing, to stay out of the way.
                if last_scan.elapsed() > Duration::from_secs(60) && !sh.status.lock().unwrap().boosted {
                    let games = load_games();
                    *sh.games.lock().unwrap() = games;
                    last_scan = std::time::Instant::now();
                }
                let paths = process_paths();
                let running = |d: &str| paths.iter().any(|p| p.starts_with(d));
                skip.retain(|d| running(d));
                // Whatever started the boost, and every tick, so games and helper processes started later get raised too.
                if sh.status.lock().unwrap().boosted && sh.settings.lock().unwrap().priority {
                    let dirs = running_dirs(&sh.games.lock().unwrap(), &paths);
                    let n: usize = dirs.iter().map(|d| raise_priority(d, &mut sh.raised.lock().unwrap())).sum();
                    if n > 0 {
                        sh.say(format!("Game priority: High ({n} process{})", if n == 1 { "" } else { "es" }));
                    }
                }
                if let Some((d, seen, since)) = &mut watching {
                    if running(d) {
                        *seen = true;
                    } else if *seen {
                        sh.say("Game closed.");
                        restore(&sh);
                        watching = None;
                    } else if since.elapsed() > GAME_START_TIMEOUT {
                        sh.say("The game didn't start.");
                        restore(&sh);
                        watching = None;
                    }
                } else if sh.settings.lock().unwrap().auto && !sh.status.lock().unwrap().boosted {
                    let games = sh.games.lock().unwrap().clone();
                    if let Some(g) = games.iter().find(|g| running(&g.dir) && !skip.contains(&g.dir)) {
                        sh.say(format!("Detected {}", g.name));
                        boost(&sh, Some(&g.name));
                        watching = Some((g.dir.clone(), true, std::time::Instant::now()));
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn boost(sh: &Shared, game: Option<&str>) {
    let s = *sh.settings.lock().unwrap();
    sh.say(format!("--- Boost{} ---", game.map(|g| format!(" for {g}")).unwrap_or_default()));
    if s.power {
        if let Some(guid) = parse_scheme(&run("powercfg", &["/getactivescheme"])) {
            if guid != HIGH_PERF {
                fs::write(dir().join("previous_scheme.txt"), guid).ok();
            }
        }
        run("powercfg", &["/setactive", HIGH_PERF]);
        let ok = parse_scheme(&run("powercfg", &["/getactivescheme"])) == Some(HIGH_PERF);
        sh.say(if ok { "Power plan: High performance" } else { "This PC has no High performance power plan; left it as it was" });
    }
    if s.close_apps {
        // No /F: apps get a normal close request so they can save their work.
        for name in parse_list(&fs::read_to_string(dir().join("kill_list.txt")).unwrap_or_default()) {
            let out = run("taskkill", &["/IM", name]);
            if out.contains("SUCCESS") {
                sh.say(format!("Closed {name}"));
            }
        }
    }
    if s.clear_ram {
        sh.say(match clear_ram(&[EMPTY_WORKING_SETS, PURGE_STANDBY]) {
            Ok(freed) => format!("Cleared RAM: {} freed, {} now available", gb(freed), gb(avail_ram())),
            Err(e) => format!("Clear RAM failed: {e}"),
        });
    }
    if s.awake {
        unsafe { SetThreadExecutionState(0x8000_0003) }; // CONTINUOUS | SYSTEM_REQUIRED | DISPLAY_REQUIRED
        sh.say("Sleep blocked while boosted");
    }
    if s.sticky {
        let mut sk = [8u32, 0]; // STICKYKEYS { cbSize, dwFlags }
        let file = dir().join("sticky_keys.txt");
        if unsafe { SystemParametersInfoW(0x3A, 8, &mut sk, 0) } != 0 && sk[1] & SKF_HOTKEYACTIVE != 0 && !file.exists() {
            fs::write(&file, sk[1].to_string()).ok();
            sk[1] &= !SKF_HOTKEYACTIVE;
            // win_ini 0: change only this session, so a crash or reboot brings the shortcut back anyway.
            unsafe { SystemParametersInfoW(0x3B, 8, &mut sk, 0) };
            sh.say("Sticky Keys shortcut off");
        }
    }
    let mut list = String::new();
    if s.services {
        list += &fs::read_to_string(dir().join("services.txt")).unwrap_or_else(|_| DEFAULT_SERVICES.into());
        list.push('\n');
    }
    if s.telemetry {
        list += TELEMETRY_SERVICES;
    }
    if !list.is_empty() {
        let file = dir().join("stopped_services.txt");
        let mut stopped = fs::read_to_string(&file).unwrap_or_default();
        // A name in both lists is only stopped once: the second time it's no longer running.
        for name in parse_list(&list) {
            if !run("sc", &["query", name]).contains("RUNNING") {
                continue;
            }
            // Saved before stopping, so the service comes back even if Occam dies right here.
            let before = stopped.len();
            stopped += &format!("{name}\n");
            if fs::write(&file, &stopped).is_err() {
                sh.say("Can't save the list of stopped services, so leaving them running");
                break;
            }
            if run("sc", &["stop", name]).contains("FAILED") {
                stopped.truncate(before);
                if stopped.is_empty() { fs::remove_file(&file).ok() } else { fs::write(&file, &stopped).ok() };
            } else {
                sh.say(format!("Stopped service {name}"));
            }
        }
    }
    MANUAL_BOOST.store(game.is_none(), Relaxed);
    let now = std::time::Instant::now();
    {
        let mut st = sh.status.lock().unwrap();
        *st = Status { boosted: true, game: game.map(Into::into), since: st.since.or(Some(now)) };
    }
    *sh.toast.lock().unwrap() = Some((true, now, None));
    sh.say("Boost ON");
}

/// Starts a service, first waiting up to 10 s if it's still shutting down (Windows refuses until then).
/// Err(true) means it's worth trying again later, Err(false) that it's disabled or uninstalled.
fn start_service(name: &str) -> Result<(), bool> {
    for _ in 0..20 {
        let state = run("sc", &["query", name]);
        if !state.contains("STOP_PENDING") {
            if state.contains("RUNNING") || state.contains("START_PENDING") {
                return Ok(());
            }
            let out = run("sc", &["start", name]);
            return if out.contains("FAILED") { Err(!out.contains(" 1058") && !out.contains(" 1060")) } else { Ok(()) };
        }
        thread::sleep(Duration::from_millis(500));
    }
    Err(true)
}

/// "Boosted for 1 h 12 min", or None for less than a minute.
fn boosted_for(minutes: u64) -> Option<String> {
    match (minutes / 60, minutes % 60) {
        (0, 0) => None,
        (0, m) => Some(format!("Boosted for {m} min")),
        (h, 0) => Some(format!("Boosted for {h} h")),
        (h, m) => Some(format!("Boosted for {h} h {m} min")),
    }
}

fn restore(sh: &Shared) {
    let file = dir().join("previous_scheme.txt");
    if let Ok(guid) = fs::read_to_string(&file) {
        run("powercfg", &["/setactive", guid.trim()]);
        fs::remove_file(file).ok();
        sh.say("Power plan restored");
    }
    unsafe { SetThreadExecutionState(0x8000_0000) }; // back to normal sleep
    for (pid, before) in sh.raised.lock().unwrap().drain(..) {
        unsafe {
            let h = OpenProcess(0x1200, 0, pid); // QUERY_LIMITED_INFORMATION | SET_INFORMATION
            if h != 0 {
                if GetPriorityClass(h) == HIGH_PRIORITY {
                    SetPriorityClass(h, before);
                }
                CloseHandle(h);
            }
        }
    }
    let file = dir().join("sticky_keys.txt");
    if let Some(flags) = fs::read_to_string(&file).ok().and_then(|f| f.trim().parse().ok()) {
        unsafe { SystemParametersInfoW(0x3B, 8, &mut [8, flags], 0) };
        fs::remove_file(file).ok();
        sh.say("Sticky Keys shortcut restored");
    }
    let file = dir().join("stopped_services.txt");
    if let Ok(list) = fs::read_to_string(&file) {
        let mut failed = String::new();
        for name in parse_list(&list) {
            match start_service(name) {
                Ok(()) => sh.say(format!("Started service {name}")),
                Err(retry) => {
                    sh.say(format!("Could not start service {name}{}", if retry { "; will try again on the next restore" } else { "" }));
                    if retry {
                        failed += &format!("{name}\n");
                    }
                }
            }
        }
        if failed.is_empty() { fs::remove_file(file).ok() } else { fs::write(file, failed).ok() };
    }
    // Popup before status: anything that sees "not boosted" can count on the popup already being up.
    let lasted = sh.status.lock().unwrap().since.and_then(|t| boosted_for(t.elapsed().as_secs() / 60));
    *sh.toast.lock().unwrap() = Some((false, std::time::Instant::now(), lasted));
    MANUAL_BOOST.store(false, Relaxed);
    *sh.status.lock().unwrap() = Status::default();
    sh.say("Boost OFF");
}

fn launch(g: &Game) -> std::io::Result<()> {
    unsafe { AllowSetForegroundWindow(u32::MAX) }; // or Windows may keep the game's window behind Occam's
    match &g.launch {
        Launch::Steam(id) => {
            let url = format!("steam://rungameid/{id}");
            if spawn_as_user(&format!("cmd /C start \"\" {url}"), &dir()) {
                return Ok(());
            }
            Command::new("cmd").args(["/C", "start", "", &url]).creation_flags(NO_WINDOW).spawn().map(drop)
        }
        Launch::Exe { exe, args, cwd } => {
            if spawn_as_user(&format!("\"{exe}\" {args}"), Path::new(cwd)) {
                return Ok(());
            }
            Command::new(exe).raw_arg(args).current_dir(cwd).spawn().map(drop)
        }
    }
}

/// Plain start of an exe, from its own folder.
fn launch_exe(exe: &str) -> Launch {
    let cwd = Path::new(exe).parent().unwrap_or(Path::new(".")).display().to_string();
    Launch::Exe { exe: exe.into(), args: String::new(), cwd }
}

/// Starts a command with the desktop's normal rights, so games don't inherit Occam's admin rights.
/// False if it couldn't (not admin, the game itself needs admin, Secondary Logon service off): start it normally then.
fn spawn_as_user(cmd: &str, cwd: &Path) -> bool {
    if !is_elevated() {
        return false;
    }
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetShellWindow(), &mut pid); // Explorer, which runs as the normal user
        let shell = if pid == 0 { 0 } else { OpenProcess(0x1000, 0, pid) };
        let (mut token, mut primary) = (0, 0);
        let ok = shell != 0
            && OpenProcessToken(shell, 0x2, &mut token) != 0 // TOKEN_DUPLICATE
            && DuplicateTokenEx(token, 0x18b, std::ptr::null(), 2, 1, &mut primary) != 0;
        let (mut cmd, cwd) = (wide(cmd), wide(&cwd.display().to_string()));
        let mut si = [0u64; 13]; // STARTUPINFOW, all defaults
        si[0] = 104; // its size
        let mut pi = [0isize; 3]; // PROCESS_INFORMATION: process, thread, ids
        let started = ok && CreateProcessWithTokenW(primary, 0, std::ptr::null(), cmd.as_mut_ptr(), NO_WINDOW, std::ptr::null(), cwd.as_ptr(), &si, &mut pi) != 0;
        for h in [shell, token, primary, pi[0], pi[1]] {
            if h != 0 {
                CloseHandle(h);
            }
        }
        started
    }
}

// ---------- UI ----------

#[derive(PartialEq, Clone, Copy)]
enum Page {
    Games,
    Boost,
    Diagnostics,
    Settings,
}

struct App {
    sh: Arc<Shared>,
    tx: mpsc::Sender<Cmd>,
    page: Page,
    admin: bool,
    new_game: String,
    kill_list: String,
    services: String,
    excluded: String,
    covers: std::collections::HashMap<String, Option<egui::TextureHandle>>,
    logo: egui::TextureHandle,
    startup: bool,
    startup_job: Option<thread::JoinHandle<bool>>, // checking or changing the start-up task; returns whether it's on
    confirm_stop: Option<String>, // heavy writer whose Stop was clicked once
    toast_hwnd: isize,            // popup window, once found and set up (0 = not yet)
    quitting: Option<std::time::Instant>, // close was requested while boosted; restoring before exit
    start_in_tray: bool,                  // started with --tray and the window isn't hidden yet
}

/// Title-bar and taskbar icon (eframe shows its own logo otherwise).
fn logo() -> image::DynamicImage {
    image::load_from_memory(include_bytes!("../assets/icon-256.png")).expect("bundled icon is a valid PNG")
}

fn window_icon() -> egui::IconData {
    let img = logo().to_rgba8();
    egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
}

static STARTED: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
/// An update replaced Occam.exe: start it once this copy has quit.
static UPDATED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Boosted by hand, so a restart after a crash should boost again (auto-boost comes back by itself).
static MANUAL_BOOST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Saves what went wrong next to the exe (there's no console to show it). If it ended the UI, starts a new copy,
/// which undoes the old one's boost and boosts again if needed.
fn crashed(why: &str, ui_gone: bool) {
    let ran = STARTED.get().map_or(Duration::ZERO, |s| s.elapsed());
    if QUITTING.load(Relaxed) && ui_gone {
        // Let the worker finish restoring, then go as asked.
        for _ in 0..200 {
            if TRAY.get().is_none_or(|(sh, _)| sh.worker_done.load(Relaxed)) {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        tray_icon(TRAY_HWND.load(Relaxed), 2); // NIM_DELETE
        std::process::exit(0);
    }
    fs::write(dir().join("crash.txt"), format!("{why}\nran for {} s\n", ran.as_secs())).ok();
    // Not after a crash soon after starting: that would just repeat.
    if ui_gone && ran > Duration::from_secs(if cfg!(debug_assertions) { 3 } else { 60 }) {
        tray_icon(TRAY_HWND.load(Relaxed), 2); // NIM_DELETE
        let arg = if MANUAL_BOOST.load(Relaxed) { "--restarted-boosted" } else { "--restarted" };
        Command::new(env::current_exe().unwrap()).arg(arg).spawn().ok();
        std::process::exit(101); // at once: the new copy waits for this one to be gone
    }
}

/// False if Occam is already running; that copy is asked to open its window instead.
/// A second copy would take the first one's boost for a crash and undo it.
/// `--boost`, `--restore` and `--quit` only pass that on to the running copy, if there is one.
fn only_instance() -> bool {
    unsafe {
        // Held until this process exits. Null means another copy owns it and we may not even open it.
        let h = CreateMutexW(std::ptr::null(), 1, wide("Local\\OccamGameBooster").as_ptr());
        let first = h != 0 && std::io::Error::last_os_error().raw_os_error() != Some(183); // ERROR_ALREADY_EXISTS
        let (msg, opening) = match env::args().nth(1).as_deref() {
            Some("--boost") => (1, false),
            Some("--restore") => (2, false),
            Some("--quit") => (3, false),
            Some("--tray" | "--restarted" | "--restarted-boosted") => (0, true),
            _ => (0x202, true), // same as clicking its tray icon
        };
        if first {
            return opening;
        }
        let hwnd = FindWindowW(wide("OccamTray").as_ptr(), std::ptr::null());
        if hwnd != 0 && msg != 0 {
            AllowSetForegroundWindow(u32::MAX);
            PostMessageW(hwnd, WM_TRAY, 0, msg);
        }
        if !opening {
            return false;
        }
        // Reopened right after Quit: the old copy is still restoring, so take over once it exits.
        h != 0 && matches!(WaitForSingleObject(h, 5000), 0 | 0x80) // WAIT_OBJECT_0 | WAIT_ABANDONED
    }
}

fn main() -> eframe::Result {
    let with_windows = env::args().any(|a| a == "--tray");
    if with_windows {
        // Before claiming the single instance, so Occam can still be opened by hand meanwhile.
        thread::sleep(Duration::from_secs(Settings::load().start_delay));
    }
    if !only_instance() {
        return Ok(());
    }
    STARTED.set(std::time::Instant::now()).ok();
    std::panic::set_hook(Box::new(|info| crashed(&info.to_string(), thread::current().name() == Some("main"))));
    use eframe::egui_wgpu::{wgpu, WgpuConfiguration, WgpuSetupCreateNew};
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    // Vulkan unless WGPU_BACKEND says otherwise (wgpu alone would pick DirectX 12 on Windows).
    setup.instance_descriptor.backends = wgpu::Backends::from_env().unwrap_or(wgpu::Backends::VULKAN);
    // wgpu reserves big memory blocks for speed by default; this UI doesn't need them.
    let default = setup.device_descriptor.clone();
    setup.device_descriptor = Arc::new(move |a| wgpu::DeviceDescriptor { memory_hints: wgpu::MemoryHints::MemoryUsage, ..(*default)(a) });
    let options = eframe::NativeOptions {
        wgpu_options: WgpuConfiguration { wgpu_setup: setup.into(), ..Default::default() },
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 660.0])
            .with_min_inner_size([720.0, 480.0])
            .with_title("Occam")
            .with_icon(window_icon()),
        ..Default::default()
    };
    let exe = env::current_exe().unwrap();
    fs::remove_file(exe.with_extension("old")).ok(); // left by an update
    let r = eframe::run_native("Occam", options, Box::new(|cc| Ok(Box::new(App::new(cc)))));
    tray_icon(TRAY_HWND.load(Relaxed), 2); // NIM_DELETE, so no dead icon lingers in the tray
    if UPDATED.load(Relaxed) {
        Command::new(exe).spawn().ok(); // the new version; it waits for this one to be gone
    }
    r
}

impl App {
    fn new(cc: &eframe::CreationContext) -> Self {
        let mut v = egui::Visuals::dark();
        v.panel_fill = BG;
        v.selection.bg_fill = Color32::from_rgb(0x1b, 0x45, 0x25); // dark green so green text on it stays readable
        v.widgets.inactive.corner_radius = 6.into();
        v.widgets.hovered.corner_radius = 6.into();
        v.widgets.active.corner_radius = 6.into();
        cc.egui_ctx.set_visuals(v);
        // A scrollbar that's always visible when there's more to see, not only on hover.
        cc.egui_ctx.all_styles_mut(|s| s.spacing.scroll = egui::style::ScrollStyle::solid());

        let admin = is_elevated();
        let sh = Arc::new(Shared {
            diag: Mutex::default(),
            diag_visible: Default::default(),
            log: Mutex::default(),
            status: Mutex::default(),
            settings: Mutex::new(Settings::load()),
            games: Mutex::new(load_games()),
            raised: Mutex::default(),
            toast: Mutex::default(),
            show: Default::default(),
            quit: Default::default(),
            worker_done: Default::default(),
            update: Mutex::default(),
            ctx: cc.egui_ctx.clone(),
        });
        sh.say(format!("Found {} games. {}", sh.games.lock().unwrap().len(), if admin { "Running as admin." } else { "Not admin: Clear RAM will be skipped." }));
        let (tx, rx) = mpsc::channel();
        // Occam isn't boosting yet, so any saved boost state means a crash left changes behind: undo them.
        if unrestored() {
            sh.say("Last boost wasn't restored (Occam closed or crashed while boosted). Restoring now.");
            tx.send(Cmd::Restore).ok();
        }
        let arg = env::args().nth(1).unwrap_or_default();
        let (with_windows, restarted) = (arg == "--tray", arg.starts_with("--restarted"));
        let s = *sh.settings.lock().unwrap();
        if restarted {
            sh.say("Occam had to restart itself (see crash.txt in the data folder).");
        }
        if with_windows && s.start_boost || arg == "--restarted-boosted" {
            tx.send(Cmd::Boost).ok();
        }
        if let Some(gpu) = &cc.wgpu_render_state {
            // A driver update, reset or running out of memory takes the graphics device away, and egui can't get it
            // back: it would crash at the next thing it draws, maybe hours later. Notice it now and start over.
            gpu.device.set_device_lost_callback(|reason, msg| crashed(&format!("Graphics device lost ({reason:?}): {msg}"), true));
            let device = gpu.device.clone();
            thread::spawn(move || loop {
                thread::sleep(Duration::from_secs(2));
                if cfg!(debug_assertions) && fs::remove_file(dir().join("lose_gpu")).is_ok() {
                    device.destroy(); // test builds: lose it on purpose, to test recovering
                }
                device.poll(eframe::egui_wgpu::wgpu::PollType::Poll).ok(); // makes it report a loss
            });
        }
        let w = sh.clone();
        thread::spawn(move || worker(w, rx));
        let u = sh.clone();
        thread::spawn(move || update_loop(u));
        if cfg!(debug_assertions) && env::var("OCCAM_PAGE").as_deref() == Ok("update") {
            // Test builds only: show the update window, for screenshots.
            let notes = "- Games you start from the tray now get boosted too\n- The boost popup no longer covers the chat in Roblox\n- Fixed a crash after the graphics driver updates".into();
            sh.update.lock().unwrap().found = Some(update::Release { build: 99, notes, sha256: String::new() });
        }
        let (h, htx) = (sh.clone(), tx.clone());
        thread::spawn(move || tray_and_hotkeys(h, htx));
        let d = sh.clone();
        thread::spawn(move || diag_loop(d));
        App {
            sh,
            tx,
            page: match env::var("OCCAM_PAGE").as_deref() {
                // Test builds only: open straight to a page, for screenshots.
                Ok("boost") if cfg!(debug_assertions) => Page::Boost,
                Ok("diagnostics") if cfg!(debug_assertions) => Page::Diagnostics,
                Ok("settings") if cfg!(debug_assertions) => Page::Settings,
                _ => Page::Games,
            },
            admin,
            new_game: String::new(),
            kill_list: fs::read_to_string(dir().join("kill_list.txt"))
                .unwrap_or_else(|_| "# One exe name per line, e.g.\n# OneDrive.exe\n# Spotify.exe\n".into()),
            services: fs::read_to_string(dir().join("services.txt")).unwrap_or_else(|_| DEFAULT_SERVICES.into()),
            excluded: excluded_list(),
            covers: Default::default(),
            logo: {
                let img = logo().thumbnail(108, 108).to_rgba8(); // 36 points at 300% scaling
                cc.egui_ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([108, 108], img.as_raw()), Default::default())
            },
            startup: false,
            startup_job: Some(thread::spawn(|| {
                let xml = run("schtasks", &["/query", "/tn", "Occam", "/xml"]);
                let on = xml.contains("<Task ");
                // Occam.exe was moved, or an older version made the task: point it here again.
                if on && !cfg!(debug_assertions) && !(xml.contains("--tray") && xml.contains(&env::current_exe().unwrap().display().to_string())) {
                    return set_startup(true);
                }
                on
            })),
            confirm_stop: None,
            toast_hwnd: 0,
            quitting: None,
            start_in_tray: with_windows && !s.start_window || restarted,
        }
    }

    /// Decodes a cover image once and caches it (None if it can't be read).
    fn texture(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        self.covers
            .entry(path.to_string())
            .or_insert_with(|| {
                let img = image::open(path).ok()?.thumbnail(420, 630).to_rgba8(); // enough for a 140x210 tile at 300% scaling
                let size = [img.width() as usize, img.height() as usize];
                Some(ctx.load_texture(path, egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()), Default::default()))
            })
            .clone()
    }

    fn sidebar(&mut self,ui: &mut egui::Ui, st: &Status) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(36.0, 36.0)));
            ui.label(RichText::new("OCCAM").color(GREEN).strong().size(30.0));
        });
        ui.label(RichText::new("game booster").color(Color32::GRAY));
        ui.label(RichText::new(concat!("v", env!("CARGO_PKG_VERSION"), " build ", env!("OCCAM_BUILD"))).small().color(Color32::GRAY))
            .on_hover_text(concat!("Commit ", env!("OCCAM_COMMIT")));
        ui.add_space(28.0);
        for (p, label) in [(Page::Games, "Games"), (Page::Boost, "Boost"), (Page::Diagnostics, "Diagnostics"), (Page::Settings, "Settings")] {
            let text = RichText::new(label).size(17.0).color(if self.page == p { GREEN } else { Color32::LIGHT_GRAY });
            if ui.add(egui::Button::selectable(self.page == p, text).min_size(vec2(158.0, 38.0))).clicked() {
                self.page = p;
            }
        }
        ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
            ui.add_space(8.0);
            if !self.admin {
                // The manifest makes Windows elevate Occam; this only shows if that was bypassed somehow.
                ui.label(RichText::new("Not running as admin").small().color(ORANGE));
            }
            ui.add_space(8.0);
            let (text, color) = if st.boosted { ("BOOSTED", GREEN) } else { ("IDLE", Color32::GRAY) };
            egui::Frame::new().stroke(Stroke::new(1.5, color)).corner_radius(14).inner_margin(egui::Margin::symmetric(12, 6)).show(ui, |ui| {
                ui.label(RichText::new(format!("● {text}")).color(color).strong());
            });
            if let Some(g) = &st.game {
                ui.label(RichText::new(g).small().color(Color32::GRAY));
            }
        });
    }

    fn games_page(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(RichText::new("My Games").strong().size(24.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let ok = !self.new_game.trim().is_empty();
                if ui.add_enabled(ok, egui::Button::new("Add game")).clicked() {
                    let path = self.new_game.trim().trim_matches('"').to_string();
                    let mut list = fs::read_to_string(dir().join("games.txt")).unwrap_or_default();
                    list.push_str(&path);
                    list.push('\n');
                    fs::write(dir().join("games.txt"), list).ok();
                    *self.sh.games.lock().unwrap() = load_games();
                    self.new_game.clear();
                }
                ui.add(TextEdit::singleline(&mut self.new_game).hint_text(r"Add another game: C:\Games\game.exe").desired_width(300.0));
            });
        });
        ui.label(RichText::new("Click a game to boost and play. Boost is undone when it closes.").color(Color32::GRAY));
        ui.add_space(12.0);

        let games = self.sh.games.lock().unwrap().clone();
        if games.is_empty() {
            ui.label("No games found. Install a Steam or GOG game, or add an .exe above.");
        }
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(18.0, 18.0);
            // Explicit rows: egui's wrapping layout doesn't wrap these tiles and cut them off at the edge.
            let per_row = (((ui.available_width() + 18.0) / (140.0 + 18.0)) as usize).max(1);
            for row in games.chunks(per_row) {
            ui.horizontal(|ui| {
                for g in row {
                    ui.vertical(|ui| {
                        ui.set_width(140.0);
                        let size = vec2(140.0, 210.0);
                        let tex = g.cover.as_ref().and_then(|c| self.texture(ui.ctx(), c));
                        let resp = match &tex {
                            Some(t) => ui.add(egui::Image::new(t).fit_to_exact_size(size).corner_radius(8).sense(Sense::click())),
                            None => {
                                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                                ui.painter().rect_filled(rect, 8.0, TILE);
                                let letter = g.name.chars().next().unwrap_or('?').to_string();
                                ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, FontId::proportional(56.0), GREEN);
                                resp
                            }
                        };
                        if resp.hovered() {
                            let p = ui.painter();
                            p.rect_filled(resp.rect, 8.0, Color32::from_black_alpha(150));
                            p.rect_stroke(resp.rect, 8.0, Stroke::new(2.0, GREEN), egui::StrokeKind::Inside);
                            p.text(resp.rect.center(), Align2::CENTER_CENTER, "PLAY", FontId::proportional(24.0), GREEN);
                        }
                        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        if resp.clicked() {
                            self.tx.send(Cmd::Play(g.clone())).ok();
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Hide from library").clicked() {
                                let mut list = fs::read_to_string(dir().join("hidden.txt")).unwrap_or_default();
                                list += &format!("{}\n", g.dir);
                                fs::write(dir().join("hidden.txt"), list).ok();
                                *self.sh.games.lock().unwrap() = load_games();
                                ui.close();
                            }
                        });
                        ui.add(egui::Label::new(RichText::new(&g.name).strong()).truncate());
                    });
                }
            });
            }
        });
    }

    fn boost_page(&mut self, ui: &mut egui::Ui, st: &Status) {
        ui.heading(RichText::new("Boost").strong().size(24.0));
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            let (label, fill) = if st.boosted { ("RESTORE", Color32::from_gray(90)) } else { ("BOOST NOW", GREEN) };
            let btn = egui::Button::new(RichText::new(label).size(26.0).strong().color(Color32::BLACK))
                .fill(fill)
                .corner_radius(36)
                .min_size(vec2(260.0, 72.0));
            if ui.add(btn).clicked() {
                self.tx.send(if st.boosted { Cmd::Restore } else { Cmd::Boost }).ok();
            }
            ui.add_space(16.0);
            ui.vertical(|ui| {
                ui.label(RichText::new(if st.boosted { "Your PC is boosted." } else { "Boost frees up your PC for gaming." }).size(16.0));
                ui.label(RichText::new("Hotkeys: Ctrl+Alt+B boost, Ctrl+Alt+R restore").color(Color32::GRAY));
            });
        });
        ui.add_space(24.0);
        ui.label(RichText::new("ACTIVITY").small().strong().color(Color32::GRAY));
        egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink(false).show(ui, |ui| {
            ui.monospace(self.sh.log.lock().unwrap().as_str());
        });
    }

    fn diagnostics_page(&mut self, ui: &mut egui::Ui) {
        let d = self.sh.diag.lock().unwrap().clone();
        let checks = health(&d, self.admin);
        ui.horizontal(|ui| {
            ui.heading(RichText::new("Diagnostics").strong().size(24.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Copy report").clicked() {
                    ui.ctx().copy_text(report(&d, &checks));
                    self.sh.say("Diagnostics report copied to clipboard");
                }
            });
        });
        ui.add_space(16.0);
        if d.threads == 0 {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Collecting system info ...");
            });
            return;
        }
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            ui.columns(2, |c| {
                card(&mut c[0], |ui| {
                    ui.label(RichText::new("CPU").small().strong().color(Color32::GRAY));
                    ui.label(RichText::new(&d.cpu_name).strong());
                    ui.label(format!("{} threads", d.threads));
                    meter(ui, d.cpu / 100.0, format!("{:.0}% used", d.cpu));
                });
                card(&mut c[1], |ui| {
                    ui.label(RichText::new("MEMORY").small().strong().color(Color32::GRAY));
                    ui.label(RichText::new(format!("{} total", gb(d.mem_total))).strong());
                    ui.label(format!("{} in use", gb(d.mem_used)));
                    meter(ui, frac(d.mem_used, d.mem_total), format!("{:.0}% used", 100.0 * frac(d.mem_used, d.mem_total)));
                });
                card(&mut c[0], |ui| {
                    ui.label(RichText::new("GPU / SYSTEM").small().strong().color(Color32::GRAY));
                    ui.label(RichText::new(&d.gpu).strong());
                    ui.label(&d.os);
                    ui.label(format!("Power plan: {}   Uptime: {}", d.plan, uptime(d.uptime_s)));
                });
                card(&mut c[1], |ui| {
                    ui.label(RichText::new("DISK C:").small().strong().color(Color32::GRAY));
                    ui.label(RichText::new(format!("{} free", gb(d.disk_free))).strong());
                    ui.label(format!("of {}", gb(d.disk_total)));
                    let used = d.disk_total.saturating_sub(d.disk_free);
                    meter(ui, frac(used, d.disk_total), format!("{:.0}% full", 100.0 * frac(used, d.disk_total)));
                });
            });
            card(ui, |ui| {
                ui.label(RichText::new("HEALTH CHECKS").small().strong().color(Color32::GRAY));
                for (ok, text) in &checks {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("●").color(if *ok { GREEN } else { ORANGE }));
                        ui.label(text);
                    });
                }
            });
            ui.columns(2, |c| {
                card(&mut c[0], |ui| {
                    ui.label(RichText::new("TOP MEMORY USERS").small().strong().color(Color32::GRAY));
                    egui::Grid::new("top").num_columns(2).spacing(vec2(40.0, 4.0)).striped(true).show(ui, |ui| {
                        for (name, bytes) in &d.top {
                            ui.label(name);
                            ui.label(format!("{} MB", bytes / (1024 * 1024)));
                            ui.end_row();
                        }
                    });
                });
                card(&mut c[1], |ui| {
                    ui.label(RichText::new("TOP DISK WRITERS").small().strong().color(Color32::GRAY));
                    if d.writers.is_empty() {
                        ui.label("Nothing writing right now");
                    }
                    egui::Grid::new("writers").num_columns(3).spacing(vec2(24.0, 4.0)).striped(true).show(ui, |ui| {
                        for (name, rate) in &d.writers {
                            let heavy = *rate > HEAVY_WRITES;
                            ui.label(if heavy { RichText::new(name).color(ORANGE) } else { RichText::new(name) });
                            ui.label(format!("{:.1} MB/s", *rate as f64 / (1024.0 * 1024.0)));
                            if heavy && !is_protected(name) {
                                if self.confirm_stop.as_deref() == Some(name.as_str()) {
                                    let b = ui.button(RichText::new("Confirm force stop").color(ORANGE));
                                    if b.on_hover_text(format!("Ends every {name}. Unsaved work in it is lost.")).clicked() {
                                        let out = run("taskkill", &["/IM", name, "/F"]);
                                        self.sh.say(format!("Stop {name}: {}", out.trim()));
                                        self.confirm_stop = None;
                                    }
                                } else if ui.button("Stop").clicked() {
                                    self.confirm_stop = Some(name.clone());
                                }
                            } else {
                                ui.label("");
                            }
                            ui.end_row();
                        }
                    });
                });
            });
        });
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        ui.heading(RichText::new("Settings").strong().size(24.0));
        ui.add_space(16.0);
        let mut s = *self.sh.settings.lock().unwrap();
        let before = s;
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if ui.available_width() >= 640.0 {
                ui.columns(2, |c| {
                    self.boost_settings(&mut c[0], &mut s);
                    self.app_settings(&mut c[1], &mut s);
                });
            } else {
                self.boost_settings(ui, &mut s);
                self.app_settings(ui, &mut s);
            }
        });
        if s != before {
            if let Err(e) = s.save() {
                self.sh.say(format!("Could not save settings: {e}"));
            }
            *self.sh.settings.lock().unwrap() = s;
        }
    }

    fn boost_settings(&mut self, ui: &mut egui::Ui, s: &mut Settings) {
        card(ui, |ui| {
            ui.label(RichText::new("WHEN BOOSTING").small().strong().color(Color32::GRAY));
            ui.add_space(6.0);
            ui.checkbox(&mut s.power, "Switch to High performance power plan");
            ui.checkbox(&mut s.close_apps, "Close background apps");
            if s.close_apps {
                egui::CollapsingHeader::new("Apps to close (one exe per line)").show(ui, |ui| {
                    let r = ui.add(TextEdit::multiline(&mut self.kill_list).code_editor().desired_rows(5).desired_width(f32::INFINITY));
                    if r.changed() {
                        fs::write(dir().join("kill_list.txt"), &self.kill_list).ok();
                    }
                });
            }
            ui.checkbox(&mut s.clear_ram, "Clear RAM");
            ui.checkbox(&mut s.awake, "Keep PC from sleeping");
            ui.checkbox(&mut s.priority, "Run the game at High priority");
            ui.checkbox(&mut s.sticky, "Turn off the Sticky Keys shortcut (Shift ×5)");
            ui.checkbox(&mut s.telemetry, "Pause Windows telemetry and error reporting")
                .on_hover_text("Stops DiagTrack, dmwappushservice and WerSvc while boosted, starts them again on restore");
            ui.checkbox(&mut s.services, "Stop Windows services")
                .on_hover_text("Stops the listed services that are running and starts them again on restore");
            if s.services {
                egui::CollapsingHeader::new("Services to stop (one service name per line)").show(ui, |ui| {
                    let r = ui.add(TextEdit::multiline(&mut self.services).code_editor().desired_rows(5).desired_width(f32::INFINITY));
                    if r.changed() {
                        fs::write(dir().join("services.txt"), &self.services).ok();
                    }
                });
            }
        });
    }

    fn app_settings(&mut self, ui: &mut egui::Ui, s: &mut Settings) {
        card(ui, |ui| {
            ui.label(RichText::new("AUTOMATION").small().strong().color(Color32::GRAY));
            ui.checkbox(&mut s.auto, "Auto-boost while a library game runs");
            egui::CollapsingHeader::new("Never treat as a game (one per line)").show(ui, |ui| {
                let r = ui.add(TextEdit::multiline(&mut self.excluded).code_editor().desired_rows(5).desired_width(f32::INFINITY));
                if r.changed() {
                    fs::write(dir().join("excluded.txt"), &self.excluded).ok();
                }
                if r.lost_focus() {
                    *self.sh.games.lock().unwrap() = load_games();
                }
            }).header_response.on_hover_text("An exe or a game's name. These leave the library and never start a boost.");
        });
        card(ui, |ui| {
            ui.label(RichText::new("STARTUP").small().strong().color(Color32::GRAY));
            if self.startup_job.as_ref().is_some_and(|j| j.is_finished()) {
                // Show what actually happened, not what was asked for.
                self.startup = self.startup_job.take().is_some_and(|j| j.join().unwrap_or(false));
            }
            let idle = self.startup_job.is_none();
            ui.horizontal(|ui| {
                if ui.add_enabled(idle, egui::Checkbox::new(&mut self.startup, "Start Occam with Windows")).changed() {
                    let (want, sh) = (self.startup, self.sh.clone());
                    self.startup_job = Some(thread::spawn(move || {
                        let on = set_startup(want);
                        sh.say(if on == want { format!("Start with Windows: {}", if on { "on" } else { "off" }) } else { "Could not change Start with Windows".into() });
                        on
                    }));
                }
                if !idle {
                    ui.spinner(); // also keeps the page repainting until the job is done
                }
            });
            ui.add_enabled_ui(self.startup, |ui| {
                ui.indent("startup", |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Start in");
                        ui.radio_value(&mut s.start_window, false, "the tray");
                        ui.radio_value(&mut s.start_window, true, "a window");
                    });
                    ui.horizontal(|ui| {
                        ui.label("Wait");
                        egui::ComboBox::from_id_salt("delay").selected_text(format!("{} seconds", s.start_delay)).show_ui(ui, |ui| {
                            for secs in [0, 15, 30, 60, 120] {
                                ui.selectable_value(&mut s.start_delay, secs, format!("{secs} seconds"));
                            }
                        });
                    }).response.on_hover_text("Lets Windows finish loading before Occam starts");
                    ui.checkbox(&mut s.start_boost, "Boost right away")
                        .on_hover_text("Stays boosted until you restore, whether or not a game is running");
                });
            });
        });
        card(ui, |ui| {
            ui.label(RichText::new("CLOSE BUTTON").small().strong().color(Color32::GRAY));
            ui.radio_value(&mut s.quit_on_close, false, "Keep running in the tray");
            ui.radio_value(&mut s.quit_on_close, true, "Quit Occam");
        });
        card(ui, |ui| {
            ui.label(RichText::new("UPDATES").small().strong().color(Color32::GRAY));
            let u = self.sh.update.lock().unwrap();
            ui.horizontal(|ui| {
                if ui.add_enabled(!u.busy, egui::Button::new("Check for updates")).clicked() {
                    let sh = self.sh.clone();
                    thread::spawn(move || sh.update_job(update::check, "You have the newest version"));
                }
                if u.busy {
                    ui.spinner();
                }
            });
            if !u.text.is_empty() {
                ui.label(&u.text);
            }
        });
        card(ui, |ui| {
            ui.label(RichText::new("GAME LIBRARY").small().strong().color(Color32::GRAY));
            ui.horizontal_wrapped(|ui| {
                if ui.button("Rescan games").clicked() {
                    *self.sh.games.lock().unwrap() = load_games();
                    self.sh.say(format!("Rescanned: {} games", self.sh.games.lock().unwrap().len()));
                }
                if ui.button("Edit added games").on_hover_text("games.txt: one .exe path per line").clicked() {
                    let f = dir().join("games.txt");
                    if !f.exists() {
                        fs::write(&f, "").ok();
                    }
                    Command::new("notepad").arg(f).spawn().ok();
                }
                if ui.button("Unhide all games").clicked() {
                    fs::remove_file(dir().join("hidden.txt")).ok();
                    *self.sh.games.lock().unwrap() = load_games();
                }
                if ui.button("Open data folder").clicked() {
                    Command::new("explorer").arg(dir()).spawn().ok();
                }
            });
        });
    }
}

impl eframe::App for App {
    // Close handling lives here, not in `ui`: eframe also runs `logic` (and only `logic`) while the window is
    // minimized or hidden, and decides on a close request in that pass.
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.closing(ctx);
    }

    fn ui(&mut self, root: &mut egui::Ui, _: &mut eframe::Frame) {
        // Start with Windows passes --tray. eframe shows the window once its first frame is painted, then runs
        // this command, so hide exactly once: hiding again would undo opening it from the tray.
        if self.start_in_tray && TRAY_HWND.load(Relaxed) != 0 {
            self.start_in_tray = false;
            root.ctx().send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        // G-SYNC/VRR makes the focused window flicker when its frame rate swings between idle and full speed,
        // so redraw every frame (vsync-locked) while focused; unfocused, egui only redraws on changes.
        if root.ctx().input(|i| i.viewport().focused).unwrap_or(false) {
            root.ctx().request_repaint();
        }
        let st = self.sh.status.lock().unwrap().clone();
        // diag_loop clears this each round, so scanning stops when the page stops being drawn (hidden, minimized).
        if self.page == Page::Diagnostics {
            self.sh.diag_visible.store(true, Relaxed);
        }
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(190.0)
            .frame(egui::Frame::new().fill(SIDEBAR).inner_margin(16))
            .show(root, |ui| self.sidebar(ui, &st));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(24))
            .show(root, |ui| match self.page {
                Page::Games => self.games_page(ui),
                Page::Boost => self.boost_page(ui, &st),
                Page::Diagnostics => self.diagnostics_page(ui),
                Page::Settings => self.settings_page(ui),
            });
        self.update_window(root.ctx(), st.boosted);
        self.toast(root.ctx());
    }
}

/// Looks for an update soon after starting and then daily, and opens the window when there's a new one.
fn update_loop(sh: Arc<Shared>) {
    let mut offered = 0;
    thread::sleep(Duration::from_secs(30)); // the network may not be up yet right after signing in
    while update::set_up() {
        // Quietly: being offline is no reason to bother anyone.
        if let Some(r) = update::check().ok().flatten().filter(|r| r.build > offered) {
            offered = r.build;
            while sh.status.lock().unwrap().boosted {
                thread::sleep(Duration::from_secs(5)); // never in front of a game
            }
            sh.update.lock().unwrap().found = Some(r);
            sh.request(&sh.show);
        }
        thread::sleep(Duration::from_secs(24 * 60 * 60));
    }
}

impl App {
    /// The window that says what's new in an update and offers to install it.
    fn update_window(&self, ctx: &egui::Context, boosted: bool) {
        let mut u = self.sh.update.lock().unwrap();
        let Some(r) = u.found.clone() else { return };
        let frame = egui::Frame::new().fill(TILE).corner_radius(12).inner_margin(20);
        egui::Modal::new(egui::Id::unique("update")).frame(frame).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.horizontal(|ui| {
                ui.add(egui::Image::new(&self.logo).fit_to_exact_size(vec2(36.0, 36.0)));
                ui.vertical(|ui| {
                    ui.label(RichText::new("A new version of Occam is ready").color(Color32::WHITE).size(20.0));
                    ui.label(RichText::new(format!("Build {} (you have build {})", r.build, env!("OCCAM_BUILD"))).color(Color32::GRAY));
                });
            });
            ui.add_space(12.0);
            ui.label(RichText::new("WHAT'S NEW").small().strong().color(Color32::GRAY));
            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| ui.label(&r.notes));
            ui.add_space(12.0);
            if !u.text.is_empty() {
                ui.colored_label(ORANGE, &u.text);
            }
            ui.horizontal(|ui| {
                let go = egui::Button::new(RichText::new("Update and restart").color(Color32::BLACK)).fill(GREEN);
                // Not while boosted: restarting would end the boost.
                if ui.add_enabled(!u.busy && !boosted, go).on_disabled_hover_text("Restore first: updating restarts Occam").clicked() {
                    let sh = self.sh.clone();
                    let r = r.clone();
                    thread::spawn(move || {
                        let install = || {
                            update::install(&r, &env::current_exe().unwrap())?;
                            UPDATED.store(true, Relaxed);
                            sh.request(&sh.quit);
                            Ok(None)
                        };
                        sh.update_job(install, "Restarting ...");
                    });
                }
                if ui.add_enabled(!u.busy, egui::Button::new("Later")).clicked() {
                    u.found = None;
                    u.text.clear();
                }
                if u.busy {
                    ui.spinner();
                }
            });
        });
    }

    /// X (or taskbar Close, Task Manager's End task) hides Occam to the tray; boosting carries on.
    /// Quit (tray menu, or X if set to quit or there's no tray icon) restores if boosted, lets the "Boost off" popup
    /// play out, then really closes.
    fn closing(&mut self, ctx: &egui::Context) {
        let has_tray = TRAY_HWND.load(Relaxed) != 0;
        let mut quit = self.sh.quit.swap(false, Relaxed);
        if ctx.input(|i| i.viewport().close_requested()) && self.quitting.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            quit |= !has_tray || self.sh.settings.lock().unwrap().quit_on_close;
        }
        if self.sh.show.swap(false, Relaxed) && self.quitting.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if quit && self.quitting.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.tx.send(Cmd::Quit).ok();
            self.quitting = Some(std::time::Instant::now());
            QUITTING.store(true, Relaxed);
        }
        // eframe skips `ui` for a hidden window, and `ui` is what draws the popup: ask for it each frame.
        if self.sh.toast.lock().unwrap().is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        }
        if let Some(at) = self.quitting {
            ctx.request_repaint();
            let done = self.sh.worker_done.load(Relaxed) && self.sh.toast.lock().unwrap().is_none();
            // 20 s cap in case restoring hangs (e.g. a service that won't start).
            if done || at.elapsed() > Duration::from_secs(20) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// "Boost on/off" card in the bottom left of the screen for ~3 seconds, over the game: fades in, fades out.
    fn toast(&mut self, ctx: &egui::Context) {
        const SHOW: f32 = 3.4;
        let Some((on, at, lasted)) = self.sh.toast.lock().unwrap().clone() else { return };
        let t = at.elapsed().as_secs_f32();
        if t >= SHOW {
            *self.sh.toast.lock().unwrap() = None;
            self.toast_hwnd = 0;
            return;
        }
        // The window is created hidden. Once it exists: turn off Windows' open/close animation (the "zoom out
        // from somewhere" effect), have it round the corners, and make it a layered window, then show it.
        if self.toast_hwnd == 0 {
            let title: Vec<u16> = TOAST_TITLE.encode_utf16().chain([0]).collect();
            let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
            if hwnd != 0 {
                unsafe {
                    DwmSetWindowAttribute(hwnd, 3, &1, 4); // DWMWA_TRANSITIONS_FORCEDISABLED = TRUE
                    DwmSetWindowAttribute(hwnd, 33, &2, 4); // DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND
                    DwmSetWindowAttribute(hwnd, 34, &-2, 4); // DWMWA_BORDER_COLOR = DWMWA_COLOR_NONE: the card has its own
                    SetWindowLongPtrW(hwnd, -20, GetWindowLongPtrW(hwnd, -20) | 0x80000); // GWL_EXSTYLE |= WS_EX_LAYERED
                }
                self.toast_hwnd = hwnd;
            }
        }
        ctx.request_repaint(); // animate every frame while it's up
        let alpha = popup_alpha(t, SHOW);
        if self.toast_hwnd != 0 {
            // Windows fades the whole window: the Vulkan surface itself can't show what's behind it.
            unsafe { SetLayeredWindowAttributes(self.toast_hwnd, 0, (alpha * 255.0) as u8, 0x2) }; // LWA_ALPHA
            // Every frame: a game opening right now may put itself above other always-on-top windows.
            unsafe { SetWindowPos(self.toast_hwnd, -1, 0, 0, 0, 0, 0x1 | 0x2 | 0x10) }; // HWND_TOPMOST; NOSIZE | NOMOVE | NOACTIVATE
        }
        let size = vec2(320.0, 88.0);
        let mut area = [0i32; 4]; // left, top, right, bottom of the main monitor without the taskbar
        unsafe { SystemParametersInfoW(0x30, 0, area.as_mut_ptr().cast(), 0) }; // SPI_GETWORKAREA
        let [left, _, _, bottom] = area.map(|v| v as f32 / ctx.pixels_per_point());
        let builder = egui::ViewportBuilder::default()
            .with_title(TOAST_TITLE)
            .with_visible(self.toast_hwnd != 0)
            .with_inner_size(size)
            .with_position([left + 20.0, bottom - size.y - 80.0])
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_active(false) // never take focus: that would minimize a fullscreen game
            .with_mouse_passthrough(true);
        let game = self.sh.status.lock().unwrap().game.clone();
        let ease = move |from: f32, secs: f32| 1.0 - (1.0 - ((t - from) / secs).clamp(0.0, 1.0)).powi(3);
        // On: the ring fills. Off: it starts green, then the ring drains and the color goes with it.
        let (accent, ring, title, detail) = if on {
            (GREEN, ease(0.15, 1.0), "Boost on", game.unwrap_or_else(|| "Your PC is ready to play".into()))
        } else {
            let off = ease(0.35, 1.0);
            (GREEN.lerp_to_gamma(Color32::from_rgb(0x9a, 0xa4, 0xb0), off), 1.0 - off, "Boost off", lasted.unwrap_or_else(|| "Everything is back to normal".into()))
        };
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("toast"), builder, |ui, _| {
            // From the popup's own window too: eframe slows repaints asked for by a hidden main window to 10 a second.
            ui.ctx().request_repaint();
            // The card fills the whole window: anything left over would show as black around it.
            let r = ui.max_rect();
            let p = ui.painter();
            let back = Color32::from_rgb(14, 16, 20);
            // Card in thin columns, so the accent can fade out to the right and a slanted streak of light can cross it.
            const COLUMNS: u32 = 80;
            let fade = move |x: f32| (1.0 - (x - r.left()) / r.width()).clamp(0.0, 1.0).powi(2);
            let streak = r.left() - 60.0 + (r.width() + 120.0) * ((t - 0.45) / 0.9);
            let mut card = egui::Mesh::default();
            for i in 0..=COLUMNS {
                let x = r.left() + r.width() * i as f32 / COLUMNS as f32;
                for (y, slant) in [(r.top(), 14.0), (r.bottom(), -14.0)] {
                    let light = if on { (-((x - streak - slant) / 20.0).powi(2)).exp() * 0.16 } else { 0.0 };
                    card.colored_vertex(egui::pos2(x, y), back.lerp_to_gamma(accent, 0.24 * fade(x)).lerp_to_gamma(Color32::WHITE, light));
                }
                if i > 0 {
                    let v = i * 2;
                    card.add_triangle(v - 2, v - 1, v);
                    card.add_triangle(v - 1, v, v + 1);
                }
            }
            p.add(card);
            let mut edge = Vec::new(); // follows Windows' 8 point corners
            egui::epaint::tessellator::path::rounded_rectangle(&mut edge, egui::epaint::RoundedRect::new(r.shrink(0.75), 7.25));
            p.add(egui::Shape::closed_line(edge, egui::epaint::PathStroke::new_uv(1.5, move |_, pos| back.lerp_to_gamma(accent, 0.15 + 0.7 * fade(pos.x)))));

            // Badge: the razor blade in a ring that draws itself, on a soft glow.
            let c = egui::pos2(r.left() + 46.0, r.center().y);
            for i in 0..12 {
                p.circle_filled(c, 40.0 - i as f32 * 1.5, accent.gamma_multiply(0.02));
            }
            p.circle_filled(c, 27.0, back); // dark inside, so the blade stands out
            p.circle_stroke(c, 27.0, Stroke::new(2.5, back.lerp_to_gamma(accent, 0.3)));
            let turn = ring * std::f32::consts::TAU;
            let arc = (0..=64).map(|i| c + 27.0 * egui::Vec2::angled(turn * i as f32 / 64.0 - std::f32::consts::FRAC_PI_2)).collect();
            p.add(egui::Shape::line(arc, Stroke::new(2.5, accent)));
            let rot = egui::emath::Rot2::from_angle(-28f32.to_radians());
            let bar = |x: f32, y: f32, w: f32, h: f32, color: Color32| {
                let corners = [vec2(x - w, y - h), vec2(x + w, y - h), vec2(x + w, y + h), vec2(x - w, y + h)];
                p.add(egui::Shape::convex_polygon(corners.map(|v| c + rot * v).to_vec(), color, Stroke::NONE));
            };
            bar(0.0, 0.0, 17.0, 8.0, accent);
            for side in [-1.0, 1.0] {
                bar(0.0, side * 7.3, 15.5, 0.7, accent.lerp_to_gamma(Color32::WHITE, 0.6)); // sharpened edge
                bar(side * 16.5, 0.0, 1.5, 2.2, back); // notch
                p.circle_filled(c + rot * vec2(side * 9.0, 0.0), 2.1, back);
            }
            bar(0.0, 0.0, 9.0, 1.0, back); // slot
            p.circle_filled(c, 2.7, back);

            // Text slides into place.
            let x = r.left() + 92.0 - 12.0 * (1.0 - ease(0.1, 0.6));
            p.text(egui::pos2(x, c.y - 12.0), Align2::LEFT_CENTER, title, FontId::proportional(24.0), Color32::WHITE);
            let mut line = egui::text::LayoutJob::simple_singleline(detail.clone(), FontId::proportional(14.0), Color32::from_rgb(0xb8, 0xc0, 0xca));
            line.wrap = egui::text::TextWrapping::truncate_at_width(r.right() - 16.0 - (r.left() + 92.0)); // long game names end in ...
            let line = p.layout_job(line);
            p.galley(egui::pos2(x, c.y + 13.0 - line.size().y / 2.0), line, Color32::WHITE);
        });
    }
}

/// Opacity of the popup at `t` seconds of `show`: eased 0.4 s fade in, eased 0.7 s fade out ending
/// 0.25 s before `show`, so the last frames on screen are fully transparent before the window closes.
fn popup_alpha(t: f32, show: f32) -> f32 {
    let smooth = |x: f32| {
        let x = x.clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    smooth(t / 0.4) * smooth((show - 0.25 - t) / 0.7)
}

impl Drop for App {
    // Closing the window while boosted puts the power plan back.
    fn drop(&mut self) {
        if self.sh.status.lock().unwrap().boosted {
            restore(&self.sh);
        }
    }
}

// ---------- diagnostics ----------

fn diag_loop(sh: Arc<Shared>) {
    // Slow, one-time info first (WMI via PowerShell takes about a second).
    let info = run(
        "powershell",
        &["-NoProfile", "-Command", "(Get-CimInstance Win32_Processor).Name; (Get-CimInstance Win32_VideoController | % Name) -join ', '; (Get-CimInstance Win32_OperatingSystem).Caption"],
    );
    let mut lines = info.lines().map(str::trim);
    {
        let mut d = sh.diag.lock().unwrap();
        d.cpu_name = lines.next().unwrap_or("Unknown CPU").into();
        d.gpu = lines.next().unwrap_or("Unknown GPU").into();
        d.os = lines.next().unwrap_or("Windows").into();
        d.threads = thread::available_parallelism().map_or(1, |n| n.get());
        // Missing value means Windows' default: Game Mode on.
        d.game_mode_off = run("reg", &["query", r"HKCU\Software\Microsoft\GameBar", "/v", "AutoGameModeEnabled"]).contains("0x0");
    }
    let mut prev = cpu_times();
    let mut prev_writes = std::collections::HashMap::new();
    let mut last = std::time::Instant::now();
    loop {
        thread::sleep(Duration::from_secs(2));
        if !sh.diag_visible.swap(false, Relaxed) {
            prev = cpu_times();
            prev_writes.clear(); // stale counters would turn minutes of writes into one huge "rate"
            continue;
        }
        let secs = last.elapsed().as_secs_f64();
        last = std::time::Instant::now();
        let now = cpu_times();
        let cpu = cpu_percent(prev, now);
        prev = now;
        let mut m = MemStatus { len: std::mem::size_of::<MemStatus>() as u32, load: 0, total_phys: 0, avail_phys: 0, rest: [0; 5] };
        let (mut free, mut total, mut _f) = (0u64, 0u64, 0u64);
        let root: Vec<u16> = "C:\\\0".encode_utf16().collect();
        unsafe {
            GlobalMemoryStatusEx(&mut m);
            GetDiskFreeSpaceExW(root.as_ptr(), &mut free, &mut total, &mut _f);
        }
        let plan = parse_plan_name(&run("powercfg", &["/getactivescheme"])).unwrap_or("?").to_string();
        let (top, writers) = process_stats(&mut prev_writes, secs, 8);
        let mut d = sh.diag.lock().unwrap();
        d.cpu = cpu;
        d.mem_total = m.total_phys;
        d.mem_used = m.total_phys - m.avail_phys;
        d.disk_free = free;
        d.disk_total = total;
        d.uptime_s = unsafe { GetTickCount64() } / 1000;
        d.plan = plan;
        d.top = top;
        d.writers = writers;
        drop(d);
        sh.ctx.request_repaint();
    }
}

/// (idle, kernel, user) CPU time; kernel time includes idle time.
fn cpu_times() -> (u64, u64, u64) {
    let (mut i, mut k, mut u) = (0, 0, 0);
    unsafe { GetSystemTimes(&mut i, &mut k, &mut u) };
    (i, k, u)
}

fn cpu_percent(a: (u64, u64, u64), b: (u64, u64, u64)) -> f32 {
    let idle = b.0.saturating_sub(a.0);
    let total = b.1.saturating_sub(a.1) + b.2.saturating_sub(a.2);
    if total == 0 { 0.0 } else { 100.0 * (1.0 - idle as f32 / total as f32) }
}

type ByName = std::collections::HashMap<String, u64>;

/// One pass over all processes: (RAM per exe, disk-write bytes/sec per exe), biggest first.
/// Processes of the same exe are added together (e.g. every chrome.exe).
/// `prev` holds each pid's write counter from the last call; rates need two calls.
/// shortcut: kernel/driver writes show under "System", which we can't open; use Resource Monitor for those.
fn process_stats(prev: &mut std::collections::HashMap<u32, u64>, secs: f64, n: usize) -> (Vec<(String, u64)>, Vec<(String, u64)>) {
    let (mut mem, mut writes, mut next) = (ByName::new(), ByName::new(), std::collections::HashMap::new());
    for pid in pids() {
        unsafe {
            let h = OpenProcess(0x1000, 0, pid); // QUERY_LIMITED_INFORMATION
            if h == 0 {
                continue;
            }
            if let Some(path) = image_path(h) {
                let name = path.rsplit('\\').next().unwrap_or(&path).to_string();
                let mut pmc = MemCounters { cb: std::mem::size_of::<MemCounters>() as u32, page_faults: 0, peak_ws: 0, ws: 0, rest: [0; 6] };
                if K32GetProcessMemoryInfo(h, &mut pmc, pmc.cb) != 0 {
                    *mem.entry(name.clone()).or_default() += pmc.ws as u64;
                }
                let mut io = [0u64; 6]; // IO_COUNTERS; [4] = WriteTransferCount
                if GetProcessIoCounters(h, io.as_mut_ptr()) != 0 {
                    if let Some(&before) = prev.get(&pid) {
                        *writes.entry(name).or_default() += (io[4].saturating_sub(before) as f64 / secs) as u64;
                    }
                    next.insert(pid, io[4]);
                }
            }
            CloseHandle(h);
        }
    }
    *prev = next;
    writes.retain(|_, rate| *rate > 0);
    (top(mem, n), top(writes, n))
}

fn top(m: ByName, n: usize) -> Vec<(String, u64)> {
    let mut v: Vec<_> = m.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

/// Processes the Stop button must never offer: killing them crashes or locks up Windows (or this app).
fn is_protected(name: &str) -> bool {
    const CRITICAL: [&str; 14] = [
        "system", "registry", "memory compression", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe",
        "services.exe", "lsass.exe", "svchost.exe", "dwm.exe", "fontdrvhost.exe", "msmpeng.exe", "occam.exe",
    ];
    CRITICAL.contains(&name.to_lowercase().as_str())
}

/// Sustained writes above this are abnormal for a background app (about 70 GB an hour).
const HEAVY_WRITES: u64 = 20 * 1024 * 1024;

fn health(d: &Diag, admin: bool) -> Vec<(bool, String)> {
    let high = d.plan.contains("High performance") || d.plan.contains("Ultimate");
    let mem = frac(d.mem_used, d.mem_total);
    let disk = frac(d.disk_free, d.disk_total);
    vec![
        (admin, if admin { "Running as admin".into() } else { "Not running as admin: Clear RAM won't work".into() }),
        (high, format!("Power plan: {}{}", d.plan, if high { "" } else { " (Boost switches it to High performance)" })),
        (!d.game_mode_off, if d.game_mode_off { "Windows Game Mode is off".into() } else { "Windows Game Mode is on".into() }),
        (mem < 0.85, format!("Memory {:.0}% used{}", mem * 100.0, if mem < 0.85 { "" } else { ": close apps or Boost" })),
        (disk > 0.10, format!("Disk C: {:.0}% free{}", disk * 100.0, if disk > 0.10 { "" } else { ": low space can cause stutter" })),
        match d.writers.first() {
            Some((name, rate)) if *rate > HEAVY_WRITES => (false, format!("Heavy disk writes: {name} at {} MB/s", rate / (1024 * 1024))),
            _ => (true, "Disk writes normal".into()),
        },
    ]
}

fn report(d: &Diag, checks: &[(bool, String)]) -> String {
    let mut s = format!(
        "CPU: {} ({} threads), {:.0}% used\nGPU: {}\nOS: {}\nRAM: {} of {} used\nDisk C: {} free of {}\nPower plan: {}\nUptime: {}\n\nChecks:\n",
        d.cpu_name, d.threads, d.cpu, d.gpu, d.os, gb(d.mem_used), gb(d.mem_total), gb(d.disk_free), gb(d.disk_total), d.plan, uptime(d.uptime_s)
    );
    for (ok, t) in checks {
        s += &format!("  [{}] {t}\n", if *ok { "OK" } else { "!!" });
    }
    s += "\nTop memory users:\n";
    for (n, b) in &d.top {
        s += &format!("  {n}: {} MB\n", b / (1024 * 1024));
    }
    s += "\nTop disk writers:\n";
    for (n, b) in &d.writers {
        s += &format!("  {n}: {:.1} MB/s\n", *b as f64 / (1024.0 * 1024.0));
    }
    s
}

fn meter(ui: &mut egui::Ui, f: f32, text: String) {
    ui.add(egui::ProgressBar::new(f).text(text).fill(if f > 0.85 { ORANGE } else { GREEN.gamma_multiply(0.7) }));
}

fn frac(a: u64, b: u64) -> f32 {
    if b == 0 { 0.0 } else { a as f32 / b as f32 }
}

fn gb(b: u64) -> String {
    format!("{:.1} GB", b as f64 / (1024.0 * 1024.0 * 1024.0))
}

fn uptime(s: u64) -> String {
    format!("{}d {}h {}m", s / 86400, s / 3600 % 24, s / 60 % 60)
}

/// "Power Scheme GUID: ...  (Balanced)" -> "Balanced"
fn parse_plan_name(s: &str) -> Option<&str> {
    Some(s.rsplit_once('(')?.1.split(')').next()?.trim())
}

fn card(ui: &mut egui::Ui,add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(TILE).corner_radius(10).inner_margin(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(12.0);
}

/// Windows silently skips admin-only apps in the Run key at logon, so start-up uses a scheduled task
/// with highest privileges (which also skips the UAC prompt). No time limit or battery rules: the
/// Task Scheduler defaults would kill Occam after 3 days and not start it on battery.
/// Returns whether start-up is on afterwards. Takes a second or two, so don't call it from the UI.
fn set_startup(on: bool) -> bool {
    // Older versions used the Run key; remove that entry either way.
    run("reg", &["delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", "Occam", "/f"]);
    if on {
        let exe = env::current_exe().unwrap().display().to_string().replace('\'', "''");
        let script = format!(
            "$a = New-ScheduledTaskAction -Execute '{exe}' -Argument '--tray'; \
             $t = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME; \
             $p = New-ScheduledTaskPrincipal -UserId $env:USERNAME -RunLevel Highest -LogonType Interactive; \
             $s = New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries; \
             Register-ScheduledTask -TaskName Occam -Action $a -Trigger $t -Principal $p -Settings $s -Force"
        );
        run("powershell", &["-NoProfile", "-Command", &script]);
    } else {
        run("schtasks", &["/delete", "/tn", "Occam", "/f"]);
    }
    run("schtasks", &["/query", "/tn", "Occam", "/xml"]).contains("<Task ")
}

// ---------- game discovery ----------

/// What to watch for an added .exe: its folder, or only the exe itself when it sits in a folder that other
/// programs share, since those would then count as the game. None if it isn't a file path.
fn exe_dir(exe: &str) -> Option<String> {
    let parent = Path::new(exe).parent()?;
    let dir = folder(&parent.display().to_string());
    Some(if parent.parent().is_none() || shared_folder(&dir) { exe.replace('/', "\\").to_lowercase() } else { dir })
}

/// True for folders that many programs live in (AppData, Downloads, Program Files, ...) and anything above them.
fn shared_folder(dir: &str) -> bool {
    if dir.len() <= 3 {
        return true; // a whole drive
    }
    let var = |v: &str| env::var(v).unwrap_or_default();
    let (home, local) = (var("USERPROFILE"), var("LOCALAPPDATA"));
    let mut shared = ["APPDATA", "ProgramData", "ProgramFiles", "ProgramFiles(x86)", "PUBLIC", "TEMP"].map(var).to_vec();
    shared.extend(["Desktop", "Downloads", "Documents"].map(|d| format!(r"{home}\{d}")));
    shared.extend([format!(r"{local}\Programs"), format!(r"{}\System32", var("windir"))]);
    shared.iter().any(|s| folder(s).starts_with(dir))
}

fn excluded_list() -> String {
    fs::read_to_string(dir().join("excluded.txt")).unwrap_or_else(|_| DEFAULT_EXCLUDED.into())
}

/// True if the list has the game's name, or an exe that sits in the game's folder (or is the added game itself).
fn is_excluded(g: &Game, list: &[&str]) -> bool {
    list.iter().any(|e| {
        let e = e.to_lowercase();
        g.name.to_lowercase() == e || e.ends_with(".exe") && (Path::new(&g.dir).join(&e).is_file() || g.dir.ends_with(&format!("\\{e}")))
    })
}

fn load_games() -> Vec<Game> {
    let mut games = steam_games();
    let roblox = roblox_game();
    // With a launcher such as Corestrap, the original Roblox often stays installed next to it, and its shortcuts still open it.
    let versions = PathBuf::from(env::var("LOCALAPPDATA").unwrap_or_default()).join(r"Roblox\Versions");
    if let Some(exe) = original_roblox(&versions).filter(|_| roblox.as_ref().is_some_and(|r| r.dir != folder(&versions.display().to_string()))) {
        games.push(Game { name: "Roblox (original)".into(), dir: folder(&versions.display().to_string()), cover: None, launch: launch_exe(&exe) });
    }
    games.extend(roblox);
    games.extend(gog_games(HKLM, r"SOFTWARE\WOW6432Node\GOG.com\Games"));
    for exe in parse_list(&fs::read_to_string(dir().join("games.txt")).unwrap_or_default()) {
        let Some(dir) = exe_dir(exe) else { continue };
        games.push(Game {
            name: Path::new(exe).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| exe.into()),
            dir,
            cover: None,
            launch: launch_exe(exe),
        });
    }
    let hidden = fs::read_to_string(dir().join("hidden.txt")).unwrap_or_default();
    let excluded = excluded_list();
    games.retain(|g| !parse_list(&hidden).contains(&g.dir.as_str()) && !is_excluded(g, &parse_list(&excluded)));
    games.sort_by_key(|g| g.name.to_lowercase());
    games
}

/// Roblox installs every update into a new Versions\version-<hash>\ folder, so the game folder is the
/// whole Versions folder, and the exe is whatever the roblox-player: link handler points to right now.
/// shortcut: Roblox Studio also lives under Versions, so it auto-boosts too; split them if that bothers anyone.
fn roblox_game() -> Option<Game> {
    let exe = parse_reg_exe(&run("reg", &["query", r"HKCR\roblox-player\shell\open\command", "/ve"]))?;
    let dir = roblox_dir(&exe).filter(|d| !shared_folder(d))?;
    Some(Game { name: "Roblox".into(), dir, cover: None, launch: launch_exe(&exe) })
}

/// The newest RobloxPlayerBeta.exe in Roblox's own Versions folder.
fn original_roblox(versions: &Path) -> Option<String> {
    let exes = fs::read_dir(versions).ok()?.flatten().map(|e| e.path().join("RobloxPlayerBeta.exe")).filter(|p| p.is_file());
    exes.max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok()).map(|p| p.display().to_string())
}

/// Where Roblox itself runs from: Roblox's own exe is in `Versions\version-xyz`, while launchers such as Bloxstrap
/// sit next to their `Versions` folder.
fn roblox_dir(exe: &str) -> Option<String> {
    let parent = folder(&Path::new(exe).parent()?.display().to_string());
    Some(match parent.find(r"\versions\") {
        Some(i) => parent[..i + r"\versions\".len()].into(),
        None => parent + r"versions\",
    })
}

/// `reg query` output `(Default)    REG_SZ    "C:\path\app.exe" %1` -> `C:\path\app.exe`
fn parse_reg_exe(out: &str) -> Option<String> {
    Some(out.split("REG_SZ").nth(1)?.split('"').nth(1)?.to_string())
}

/// GOG's installers (with or without Galaxy) register each game under its id.
fn gog_games(root: isize, key: &str) -> Vec<Game> {
    let game = |id: String| {
        let get = |name: &str| reg_str(root, &format!(r"{key}\{id}"), name).filter(|v| !v.is_empty());
        if get("dependsOn").is_some() {
            return None; // DLC
        }
        let dir = folder(&get("path")?);
        if shared_folder(&dir) {
            return None;
        }
        let exe = get("launchCommand").or_else(|| get("exe"))?;
        // Old games run in DOSBox or ScummVM, which need GOG's arguments and working folder.
        let launch = match launch_exe(exe.trim_matches('"')) {
            Launch::Exe { exe, cwd, .. } => Launch::Exe { exe, args: get("launchParam").unwrap_or_default(), cwd: get("workingDir").unwrap_or(cwd) },
            other => other,
        };
        Some(Game { name: get("gameName")?, dir, cover: None, launch })
    };
    reg_subkeys(root, key).into_iter().filter_map(game).collect()
}

fn steam_games() -> Vec<Game> {
    let out = run("reg", &["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"]);
    let Some(steam) = out.split("REG_SZ").nth(1).map(|s| s.trim().replace('/', "\\")) else { return vec![] };
    let vdf = fs::read_to_string(Path::new(&steam).join(r"steamapps\libraryfolders.vdf")).unwrap_or_default();
    let mut libs: Vec<String> = vdf.lines().filter_map(|l| vdf_val(l, "path")).collect();
    if libs.is_empty() {
        libs.push(steam.clone());
    }
    let mut games = vec![];
    for lib in libs {
        let Ok(entries) = fs::read_dir(Path::new(&lib).join("steamapps")) else { continue };
        for e in entries.flatten() {
            if !e.file_name().to_string_lossy().starts_with("appmanifest_") {
                continue;
            }
            let acf = fs::read_to_string(e.path()).unwrap_or_default();
            let get = |k| acf.lines().find_map(|l| vdf_val(l, k));
            let (Some(id), Some(name), Some(inst)) = (get("appid"), get("name"), get("installdir")) else { continue };
            if ["228980", "431960"].contains(&id.as_str()) {
                continue; // Steamworks Redistributables and Wallpaper Engine: always running or not games
            }
            games.push(Game {
                name,
                dir: folder(&format!(r"{lib}\steamapps\common\{inst}")),
                cover: steam_cover(&steam, &id),
                launch: Launch::Steam(id),
            });
        }
    }
    games
}

/// Steam keeps the portrait cover in appcache\librarycache\<appid>\, sometimes one hashed folder deeper,
/// named library_600x900.jpg (older) or library_capsule.jpg (newer).
fn steam_cover(steam: &str, id: &str) -> Option<String> {
    let d = Path::new(steam).join(r"appcache\librarycache").join(id);
    let mut dirs = vec![d.clone()];
    dirs.extend(fs::read_dir(&d).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
    ["library_600x900.jpg", "library_capsule.jpg"]
        .iter()
        .flat_map(|name| dirs.iter().map(move |d| d.join(name)))
        .find(|p| p.exists())
        .map(|p| p.display().to_string())
}

// ---------- helpers ----------

const HKLM: isize = 0x8000_0002u32 as i32 as isize;

/// A text value from the registry.
fn reg_str(root: isize, key: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 2048];
    let mut bytes = std::mem::size_of_val(&buf) as u32;
    let err = unsafe { RegGetValueW(root, wide(key).as_ptr(), wide(name).as_ptr(), 0x2, std::ptr::null_mut(), buf.as_mut_ptr(), &mut bytes) }; // RRF_RT_REG_SZ
    (err == 0).then(|| String::from_utf16_lossy(&buf[..bytes as usize / 2]).trim_end_matches('\0').to_string())
}

fn reg_subkeys(root: isize, key: &str) -> Vec<String> {
    let (mut h, mut names) = (0, vec![]);
    unsafe {
        if RegOpenKeyExW(root, wide(key).as_ptr(), 0, 0x8, &mut h) != 0 {
            return names; // KEY_ENUMERATE_SUB_KEYS; usually just means the launcher isn't installed
        }
        loop {
            let (mut buf, mut len) = ([0u16; 256], 256);
            let none = std::ptr::null_mut();
            if RegEnumKeyExW(h, names.len() as u32, buf.as_mut_ptr(), &mut len, none, none.cast(), none, none.cast()) != 0 {
                break;
            }
            names.push(String::from_utf16_lossy(&buf[..len as usize]));
        }
        RegCloseKey(h);
    }
    names
}

fn dir() -> PathBuf {
    env::current_exe().unwrap().parent().unwrap().to_path_buf()
}

fn pids() -> Vec<u32> {
    let mut pids = vec![0u32; 8192];
    let mut needed = 0u32;
    unsafe { K32EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut needed) };
    pids.truncate(needed as usize / 4);
    pids
}

/// Lowercase exe paths of every process we can open. Not those at Idle priority: that's a game waiting in the
/// background, such as Roblox in the tray, and it would keep the PC boosted when nobody is playing.
fn process_paths() -> Vec<String> {
    pids()
        .into_iter()
        .filter_map(|pid| unsafe {
            let h = OpenProcess(0x1000, 0, pid); // QUERY_LIMITED_INFORMATION
            if h == 0 {
                return None;
            }
            let p = image_path(h).filter(|_| GetPriorityClass(h) != 0x40); // IDLE_PRIORITY_CLASS
            CloseHandle(h);
            p.map(|p| p.to_lowercase()).filter(|p| !is_crash_handler(p))
        })
        .collect()
}

/// Crash handlers sit in the game's folder and can outlive it (Roblox's stays while Roblox waits in the tray).
fn is_crash_handler(path: &str) -> bool {
    let exe = path.rsplit('\\').next().unwrap_or(path).to_lowercase();
    ["crashhandler", "crashpad", "crashreport"].iter().any(|c| exe.contains(c))
}

/// Set every process running from `game_dir` to High priority, once each (if the game changes it back, that's
/// its choice); returns how many were changed and adds them to `raised`, so restore can undo it.
fn raise_priority(game_dir: &str, raised: &mut Vec<(u32, u32)>) -> usize {
    let before = raised.len();
    for pid in pids() {
        if raised.iter().any(|r| r.0 == pid) {
            continue;
        }
        unsafe {
            let h = OpenProcess(0x1200, 0, pid); // QUERY_LIMITED_INFORMATION | SET_INFORMATION
            if h == 0 {
                continue; // anti-cheat protected games refuse this; nothing to do
            }
            if image_path(h).is_some_and(|p| p.to_lowercase().starts_with(game_dir) && !is_crash_handler(&p)) {
                let old = GetPriorityClass(h);
                // 0x40: Idle, so a background process (see process_paths); leave it there.
                if ![0, 0x40, HIGH_PRIORITY].contains(&old) && SetPriorityClass(h, HIGH_PRIORITY) != 0 {
                    raised.push((pid, old));
                }
            }
            CloseHandle(h);
        }
    }
    raised.len() - before
}

fn image_path(h: isize) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) };
    (ok != 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
}

fn run(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd)
        .args(args)
        .creation_flags(NO_WINDOW)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
        .unwrap_or_default()
}

/// Normalized folder prefix: lowercase, backslashes, trailing '\' (so "game" doesn't match "game2").
fn folder(p: &str) -> String {
    let p = p.replace('/', "\\").to_lowercase();
    if p.ends_with('\\') { p } else { p + "\\" }
}

/// One Valve KeyValues line: `"key"		"value"` -> value (with `\\` unescaped).
fn vdf_val(line: &str, key: &str) -> Option<String> {
    let p: Vec<&str> = line.trim().split('"').collect();
    (p.len() >= 4 && p[1].eq_ignore_ascii_case(key)).then(|| p[3].replace(r"\\", r"\"))
}

/// "Power Scheme GUID: 381b4222-...  (Balanced)" -> "381b4222-..."
fn parse_scheme(s: &str) -> Option<&str> {
    s.split("GUID:").nth(1)?.split_whitespace().next()
}

/// Non-empty, non-# lines.
fn parse_list(s: &str) -> Vec<&str> {
    s.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gog() {
        let key = format!(r"Software\OccamTest{}", std::process::id());
        let full = format!(r"HKCU\{key}");
        let set = |id: &str, vals: &[(&str, &str)]| {
            for (n, v) in vals {
                run("reg", &["add", &format!(r"{full}\{id}"), "/v", n, "/d", v, "/f"]);
            }
        };
        set("1", &[("gameName", "Pokémon™ Quest"), ("path", r"D:\GOG Games\Quést"), ("exe", r"D:\GOG Games\Quést\q.exe"), ("dependsOn", "")]);
        set("2", &[("gameName", "Old Game"), ("path", r"D:\GOG Games\Old"), ("launchCommand", r"D:\GOG Games\Old\DOSBOX\dosbox.exe"),
            ("launchParam", r"-conf ..\old.conf -exit"), ("workingDir", r"D:\GOG Games\Old\DOSBOX")]);
        set("3", &[("gameName", "Some DLC"), ("path", r"D:\GOG Games\Old"), ("exe", r"D:\x.exe"), ("dependsOn", "2")]);
        set("4", &[("gameName", "Whole drive"), ("path", "D:"), ("exe", r"D:\x.exe")]);
        set("5", &[("gameName", "No path")]);
        let games = gog_games(0x8000_0001u32 as i32 as isize, &key); // HKEY_CURRENT_USER
        run("reg", &["delete", &full, "/f"]);
        let got: Vec<_> = games.iter().map(|g| match &g.launch {
            Launch::Exe { exe, args, cwd } => [&g.name, &g.dir, exe, args, cwd].map(String::as_str),
            _ => panic!("not an exe"),
        }).collect();
        assert_eq!(got[0], ["Pokémon™ Quest", r"d:\gog games\quést\", r"D:\GOG Games\Quést\q.exe", "", r"D:\GOG Games\Quést"]);
        assert_eq!(got[1], ["Old Game", r"d:\gog games\old\", r"D:\GOG Games\Old\DOSBOX\dosbox.exe", r"-conf ..\old.conf -exit", r"D:\GOG Games\Old\DOSBOX"]);
        assert!(gog_games(HKLM, r"SOFTWARE\OccamNoSuchKey").is_empty());
        // Arguments and working folder really reach the program.
        let tmp = env::temp_dir().join(format!("occam test {}", std::process::id()));
        fs::create_dir(&tmp).unwrap();
        let start = Launch::Exe { exe: env::var("ComSpec").unwrap(), args: "/C echo ok> \"started here.txt\"".into(), cwd: tmp.display().to_string() };
        launch(&Game { name: String::new(), dir: String::new(), cover: None, launch: start }).unwrap();
        thread::sleep(Duration::from_secs(1));
        let started = tmp.join("started here.txt").exists();
        fs::remove_dir_all(&tmp).unwrap();
        assert!(started);
        assert!(shared_folder(r"d:\"));
        assert_eq!(got.len(), 2);
    }

    #[test]
    fn parsers() {
        assert_eq!([0, 5, 60, 72].map(boosted_for), [None, Some("Boosted for 5 min".into()), Some("Boosted for 1 h".into()), Some("Boosted for 1 h 12 min".into())]);
        assert_eq!(
            parse_scheme("Power Scheme GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (Balanced)\r\n"),
            Some("381b4222-f694-41f0-9685-ff5bb260df2e")
        );
        assert_eq!(parse_scheme("garbage"), None);
        assert_eq!(parse_list("# c\n chrome.exe \n\nDiscord.exe"), vec!["chrome.exe", "Discord.exe"]);
        assert_eq!(vdf_val("\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"", "path").as_deref(), Some(r"D:\SteamLibrary"));
        assert_eq!(vdf_val("\t\"name\"\t\t\"Portal 2\"", "path"), None);
        assert_eq!(folder("C:/Games/Foo"), r"c:\games\foo\");
        assert_eq!(folder(r"C:\Games\Foo\"), r"c:\games\foo\");
        assert!(!pids().is_empty());
        assert_eq!(parse_plan_name("Power Scheme GUID: 381b  (Balanced)\r\n"), Some("Balanced"));
        assert_eq!(cpu_percent((0, 0, 0), (75, 100, 0)), 25.0); // 75 of 100 ticks idle
        assert_eq!(cpu_percent((5, 5, 5), (5, 5, 5)), 0.0);
        assert_eq!(uptime(90061), "1d 1h 1m");
        let mut prev = std::collections::HashMap::new();
        let (mem, writes) = process_stats(&mut prev, 1.0, 3);
        assert!(!mem.is_empty() && writes.is_empty() && !prev.is_empty()); // first call: no rates yet
        let m: ByName = [("a".into(), 1), ("b".into(), 3), ("c".into(), 2)].into();
        assert_eq!(top(m, 2), vec![("b".to_string(), 3), ("c".to_string(), 2)]);
        let heavy = Diag { writers: vec![("nvcontainer.exe".into(), 50 * 1024 * 1024)], ..Default::default() };
        assert!(health(&heavy, true).iter().any(|(ok, t)| !ok && t.contains("nvcontainer.exe at 50 MB/s")));
        assert!(health(&Diag::default(), true).iter().any(|(ok, t)| *ok && t == "Disk writes normal"));
        assert!(is_protected("svchost.exe") && is_protected("CSRSS.EXE") && is_protected("System"));
        assert!(!is_protected("nvcontainer.exe") && !is_protected("SearchIndexer.exe"));
        assert_eq!(window_icon().width, 256);
        let reg = "\r\nHKEY_CLASSES_ROOT\\roblox-player\\shell\\open\\command\r\n    (Default)    REG_SZ    \"C:\\R\\Versions\\version-1\\RobloxPlayerBeta.exe\" %1\r\n";
        assert_eq!(parse_reg_exe(reg).as_deref(), Some(r"C:\R\Versions\version-1\RobloxPlayerBeta.exe"));
        assert_eq!(parse_reg_exe("ERROR: not found"), None);
        assert_eq!(roblox_dir(r"C:\R\Versions\version-1\RobloxPlayerBeta.exe").as_deref(), Some(r"c:\r\versions\"));
        for exe in ["RobloxCrashHandler.exe", "UnityCrashHandler64.exe", "crashpad_handler.exe", "CrashReportClient.exe"] {
            assert!(is_crash_handler(&format!(r"C:\Game\{exe}")));
        }
        assert!(!is_crash_handler(r"C:\crashpad\CrashBandicootNSaneTrilogy.exe")); // a real game
        // A process counts as running, until it puts itself in the background.
        let mut ping = Command::new("ping").args(["-n", "20", "127.0.0.1"]).creation_flags(NO_WINDOW).spawn().unwrap();
        thread::sleep(Duration::from_millis(300));
        let pings = || process_paths().iter().filter(|p| p.ends_with(r"\ping.exe")).count();
        let normal = pings();
        unsafe { SetPriorityClass(std::os::windows::io::AsRawHandle::as_raw_handle(&ping) as isize, 0x40) };
        let idle = pings();
        ping.kill().unwrap();
        ping.wait().unwrap();
        assert_eq!(idle + 1, normal);
        assert_eq!(roblox_dir(r"C:\L\Corestrap\Corestrap.exe").as_deref(), Some(r"c:\l\corestrap\versions\")); // not all of c:\l
        assert!(should_purge(2 * GB, 3 * GB));
        assert!(!should_purge(6 * GB, 3 * GB)); // plenty free
        assert!(!should_purge(2 * GB, GB / 2)); // nothing worth purging
        assert_eq!(parse_list(DEFAULT_SERVICES).len(), 22);
        assert_eq!(parse_list(TELEMETRY_SERVICES), vec!["DiagTrack", "dmwappushservice", "WerSvc"]);
        assert_eq!(std::mem::size_of::<Msg>(), 48); // Win32 MSG on 64-bit
        assert_eq!(std::mem::size_of::<NotifyIconData>(), 976); // NOTIFYICONDATAW on 64-bit
        assert_eq!(std::mem::size_of::<WndClass>(), 72); // WNDCLASSW on 64-bit
        assert_eq!(popup_alpha(0.0, 2.8), 0.0); // starts invisible
        assert!(popup_alpha(0.2, 2.8) < popup_alpha(0.35, 2.8)); // still fading in
        assert!(popup_alpha(1.2, 2.8) > 0.8); // fully up mid-way
        assert!(popup_alpha(2.2, 2.8) < popup_alpha(1.9, 2.8)); // fading out
        assert_eq!(popup_alpha(2.6, 2.8), 0.0); // fully gone before the window closes
        assert_eq!(raise_priority(r"z:\no such game\", &mut vec![]), 0);
        let s = Settings { start_delay: 30, quit_on_close: true, power: false, ..Settings::parse("") };
        assert!(Settings::parse(&s.text()) == s); // every setting survives saving and loading
        assert!(Settings::parse("").telemetry && !Settings::parse("").services); // defaults
        assert!(!Settings::parse("services=1").start_boost && Settings::parse("start_delay=99999").start_delay == 600);
        assert_eq!(exe_dir(r"C:\Games\Foo\foo.exe").as_deref(), Some(r"c:\games\foo\"));
        assert_eq!(exe_dir("C:/Game.exe").as_deref(), Some(r"c:\game.exe")); // not "c:\", which is every program
        assert_eq!(exe_dir(r"C:\"), None);
        // A game or launcher in a shared folder must never make every program there count as the game.
        for v in ["LOCALAPPDATA", "APPDATA", "USERPROFILE", "ProgramFiles", "windir"] {
            let exe = format!(r"{}\Game.exe", env::var(v).unwrap());
            assert_eq!(exe_dir(&exe), Some(exe.to_lowercase()));
        }
        let own = format!(r"{}\Corestrap\Corestrap.exe", env::var("LOCALAPPDATA").unwrap());
        assert!(exe_dir(&own).unwrap().ends_with(r"\corestrap\")); // its own folder is fine
        assert_eq!(exe_dir("C:"), None);
        assert_eq!(start_service("occam_no_such_service"), Err(false)); // not installed: don't retry forever
        let game = |dir: &str| Game { name: dir.into(), dir: dir.into(), cover: None, launch: launch_exe(dir) };
        let games = [game(r"c:\a\"), game(r"c:\b\")];
        let calc = Game { name: "Some Tool".into(), ..game(&folder(&env::var("windir").unwrap())) };
        assert!(is_excluded(&calc, &["Explorer.EXE"]) && is_excluded(&calc, &["some tool"])); // by exe in its folder, by name
        assert!(!is_excluded(&calc, &["LosslessScaling.exe", "Some", "Tool"])); // not by part of a name
        assert!(is_excluded(&game(r"c:\game.exe"), &["Game.exe"]));
        assert_eq!(parse_list(DEFAULT_EXCLUDED), ["LosslessScaling.exe"]);
        assert_eq!(running_dirs(&games, &[r"c:\b\bin\b.exe".into(), r"c:\c.exe".into()]), vec![r"c:\b\"]);
        if !is_elevated() {
            assert!(clear_ram(&[PURGE_STANDBY]).is_err()); // without admin it must say so, not pretend
        }
    }

    /// Run from an admin terminal: cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn clear_ram_as_admin() {
        assert!(is_elevated(), "run this test from an administrator terminal");
        let freed = clear_ram(&[EMPTY_WORKING_SETS, PURGE_STANDBY]).expect("clear_ram failed");
        println!("freed {}", gb(freed));
        let (free, standby) = mem_lists().expect("mem_lists failed");
        println!("free {}, standby {}", gb(free), gb(standby));
        assert!(standby < GB, "standby cache should be nearly empty right after a purge");
    }
}
