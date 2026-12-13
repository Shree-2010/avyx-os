//! AVYX System Monitor: CPU, memory, network and processes, read from /proc. "End process" sends SIGTERM to a process
//! of the signed-in user (the kernel refuses everything else).
use avyx_apps::{button, run};
use avyx_core::config::px;
use avyx_ui::widgets::label;
use gtk::glib;
use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::fs;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

const HISTORY: usize = 60;

#[derive(Default, Clone)]
struct CpuSample {
    total: u64,
    idle: u64,
}

fn read_cpu() -> CpuSample {
    let s = fs::read_to_string("/proc/stat").unwrap_or_default();
    let line = s.lines().next().unwrap_or("");
    let v: Vec<u64> = line.split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
    if v.len() < 5 {
        return CpuSample::default();
    }
    CpuSample { total: v.iter().sum(), idle: v[3] + v[4] }
}

fn meminfo() -> HashMap<String, u64> {
    let mut m = HashMap::new();
    for l in fs::read_to_string("/proc/meminfo").unwrap_or_default().lines() {
        let mut it = l.split_whitespace();
        if let (Some(k), Some(v)) = (it.next(), it.next()) {
            m.insert(k.trim_end_matches(':').to_string(), v.parse().unwrap_or(0));
        }
    }
    m
}

fn net_bytes() -> (u64, u64) {
    let mut rx = 0;
    let mut tx = 0;
    for l in fs::read_to_string("/proc/net/dev").unwrap_or_default().lines().skip(2) {
        let Some((name, rest)) = l.split_once(':') else { continue };
        if name.trim() == "lo" {
            continue;
        }
        let f: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if f.len() >= 9 {
            rx += f[0];
            tx += f[8];
        }
    }
    (rx, tx)
}

#[derive(Clone)]
struct Proc {
    pid: u32,
    name: String,
    ticks: u64,
    rss_kb: u64,
    cpu: f64,
}

fn read_procs() -> Vec<Proc> {
    let mut v = Vec::new();
    let Ok(rd) = fs::read_dir("/proc") else { return v };
    for e in rd.flatten() {
        let fname = e.file_name().to_string_lossy().to_string();
        let Ok(pid) = fname.parse::<u32>() else { continue };
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else { continue };
        // the name is in parentheses and may contain spaces
        let (Some(a), Some(b)) = (stat.find('('), stat.rfind(')')) else { continue };
        let name = stat[a + 1..b].to_string();
        let rest: Vec<&str> = stat[b + 2..].split_whitespace().collect();
        if rest.len() < 22 {
            continue;
        }
        let ut: u64 = rest[11].parse().unwrap_or(0);
        let st: u64 = rest[12].parse().unwrap_or(0);
        let rss_pages: u64 = rest[21].parse().unwrap_or(0);
        v.push(Proc { pid, name, ticks: ut + st, rss_kb: rss_pages * 4, cpu: 0.0 });
    }
    v
}

fn fmt_bytes(b: f64) -> String {
    if b >= 1048576.0 {
        format!("{:.1} MB/s", b / 1048576.0)
    } else {
        format!("{:.0} KB/s", b / 1024.0)
    }
}

fn mb(kb: u64) -> String {
    if kb >= 1024 * 1024 {
        format!("{:.1} GB", kb as f64 / 1048576.0)
    } else {
        format!("{} MB", kb / 1024)
    }
}

struct Mon {
    prev_cpu: RefCell<CpuSample>,
    prev_ticks: RefCell<HashMap<u32, u64>>,
    prev_net: RefCell<(u64, u64)>,
    hist: RefCell<Vec<f64>>,
    cpu_now: RefCell<f64>,
    cpu_label: gtk::Label,
    mem_label: gtk::Label,
    mem_bar: gtk::LevelBar,
    swap_label: gtk::Label,
    net_label: gtk::Label,
    up_label: gtk::Label,
    graph: gtk::DrawingArea,
    list: gtk::ListBox,
    selected: RefCell<Option<u32>>,
    cores: usize,
}

impl Mon {
    fn tick(&self) {
        // cpu
        let now = read_cpu();
        let prev = self.prev_cpu.replace(now.clone());
        let dt = now.total.saturating_sub(prev.total) as f64;
        let di = now.idle.saturating_sub(prev.idle) as f64;
        let cpu = if dt > 0.0 { (1.0 - di / dt) * 100.0 } else { 0.0 };
        *self.cpu_now.borrow_mut() = cpu;
        {
            let mut h = self.hist.borrow_mut();
            h.push(cpu);
            if h.len() > HISTORY {
                h.remove(0);
            }
        }
        self.cpu_label.set_text(&format!("CPU  {:.0}%   ({} cores)", cpu, self.cores));
        self.graph.queue_draw();
        // memory
        let m = meminfo();
        let total = *m.get("MemTotal").unwrap_or(&1);
        let avail = *m.get("MemAvailable").unwrap_or(&0);
        let used = total.saturating_sub(avail);
        self.mem_label.set_text(&format!("Memory  {} of {} used", mb(used), mb(total)));
        self.mem_bar.set_value(used as f64 / total.max(1) as f64);
        let st = *m.get("SwapTotal").unwrap_or(&0);
        let sf = *m.get("SwapFree").unwrap_or(&0);
        self.swap_label.set_text(&if st == 0 { "Swap  none".to_string() } else { format!("Swap  {} of {} used", mb(st - sf), mb(st)) });
        // network
        let n = net_bytes();
        let pn = self.prev_net.replace(n);
        self.net_label.set_text(&format!("Network  ↓ {}   ↑ {}", fmt_bytes(n.0.saturating_sub(pn.0) as f64), fmt_bytes(n.1.saturating_sub(pn.1) as f64)));
        // uptime
        let up: f64 = fs::read_to_string("/proc/uptime").ok().and_then(|s| s.split_whitespace().next().and_then(|x| x.parse().ok())).unwrap_or(0.0);
        self.up_label.set_text(&format!("Up {}h {}m", (up / 3600.0) as u64, ((up % 3600.0) / 60.0) as u64));
        // processes
        let mut procs = read_procs();
        let pt = self.prev_ticks.replace(procs.iter().map(|p| (p.pid, p.ticks)).collect());
        let ticks_per_cpu_total = dt / self.cores.max(1) as f64; // jiffies elapsed per core
        for p in procs.iter_mut() {
            let before = pt.get(&p.pid).copied().unwrap_or(p.ticks);
            p.cpu = if ticks_per_cpu_total > 0.0 { p.ticks.saturating_sub(before) as f64 / ticks_per_cpu_total * 100.0 } else { 0.0 };
        }
        procs.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal).then(b.rss_kb.cmp(&a.rss_kb)));
        procs.truncate(60);
        let sel = *self.selected.borrow();
        while let Some(c) = self.list.first_child() {
            self.list.remove(&c);
        }
        for p in procs {
            let row = gtk::ListBoxRow::new();
            let hb = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
            hb.set_margin_top(px(4));
            hb.set_margin_bottom(px(4));
            hb.set_margin_start(px(10));
            hb.set_margin_end(px(10));
            let name = label(&p.name, "");
            name.set_hexpand(true);
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let cpu = label(&format!("{:.1}%", p.cpu), "dim-label");
            cpu.set_width_chars(7);
            cpu.set_xalign(1.0);
            let mem = label(&mb(p.rss_kb), "dim-label");
            mem.set_width_chars(9);
            mem.set_xalign(1.0);
            let pid = label(&p.pid.to_string(), "dim-label");
            pid.set_width_chars(7);
            pid.set_xalign(1.0);
            hb.append(&name);
            hb.append(&cpu);
            hb.append(&mem);
            hb.append(&pid);
            row.set_child(Some(&hb));
            row.set_widget_name(&p.pid.to_string());
            self.list.append(&row);
            if Some(p.pid) == sel {
                self.list.select_row(Some(&row));
            }
        }
    }
}

fn main() -> glib::ExitCode {
    run("org.avyx.monitor", "System Monitor", 760, 620, |win| {
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        let m = Rc::new(Mon {
            prev_cpu: RefCell::new(read_cpu()),
            prev_ticks: RefCell::new(HashMap::new()),
            prev_net: RefCell::new(net_bytes()),
            hist: RefCell::new(Vec::new()),
            cpu_now: RefCell::new(0.0),
            cpu_label: label("CPU", "pop-title"),
            mem_label: label("Memory", "pop-title"),
            mem_bar: gtk::LevelBar::for_interval(0.0, 1.0),
            swap_label: label("Swap", "dim-label"),
            net_label: label("Network", "dim-label"),
            up_label: label("", "dim-label"),
            graph: gtk::DrawingArea::new(),
            list: gtk::ListBox::new(),
            selected: RefCell::new(None),
            cores,
        });
        m.graph.set_content_height(px(120));
        m.graph.set_hexpand(true);
        let mm = m.clone();
        m.graph.set_draw_func(move |_, cr, w, h| {
            let (w, h) = (w as f64, h as f64);
            let ink = if avyx_ui::theme::is_light() { 0.0 } else { 1.0 };
            cr.set_source_rgba(ink, ink, ink, 0.06);
            cr.rectangle(0.0, 0.0, w, h);
            let _ = cr.fill();
            let hist = mm.hist.borrow();
            if hist.len() < 2 {
                return;
            }
            let step = w / (HISTORY as f64 - 1.0);
            let x0 = w - step * (hist.len() as f64 - 1.0);
            cr.move_to(x0, h);
            for (i, v) in hist.iter().enumerate() {
                cr.line_to(x0 + step * i as f64, h - (v / 100.0) * h);
            }
            cr.line_to(w, h);
            cr.close_path();
            cr.set_source_rgba(0.04, 0.52, 1.0, 0.30);
            let _ = cr.fill_preserve();
            cr.set_source_rgba(0.04, 0.52, 1.0, 1.0);
            cr.set_line_width(2.0);
            let _ = cr.stroke();
        });

        let stack = gtk::Stack::new();
        let switcher = gtk::StackSwitcher::new();
        switcher.set_stack(Some(&stack));
        switcher.set_halign(gtk::Align::Center);

        let res = gtk::Box::new(gtk::Orientation::Vertical, px(10));
        res.set_margin_start(px(20));
        res.set_margin_end(px(20));
        res.set_margin_top(px(12));
        res.append(&m.cpu_label);
        res.append(&m.graph);
        res.append(&m.mem_label);
        res.append(&m.mem_bar);
        res.append(&m.swap_label);
        res.append(&m.net_label);
        res.append(&m.up_label);
        stack.add_titled(&res, Some("res"), "Resources");

        let procs = gtk::Box::new(gtk::Orientation::Vertical, px(6));
        let head = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        head.set_margin_start(px(20));
        head.set_margin_end(px(20));
        head.set_margin_top(px(8));
        let h1 = label("Process", "pop-sec");
        h1.set_hexpand(true);
        head.append(&h1);
        for (t, wch) in [("CPU", 7), ("Memory", 9), ("PID", 7)] {
            let l = label(t, "pop-sec");
            l.set_width_chars(wch);
            l.set_xalign(1.0);
            head.append(&l);
        }
        procs.append(&head);
        m.list.set_selection_mode(gtk::SelectionMode::Single);
        let mm = m.clone();
        m.list.connect_row_selected(move |_, row| {
            *mm.selected.borrow_mut() = row.and_then(|r| r.widget_name().parse().ok());
        });
        let sc = gtk::ScrolledWindow::new();
        sc.set_vexpand(true);
        sc.set_child(Some(&m.list));
        procs.append(&sc);
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, px(10));
        bar.set_margin_start(px(20));
        bar.set_margin_end(px(20));
        bar.set_margin_bottom(px(12));
        let end = button("End process", "danger");
        let mm = m.clone();
        end.connect_clicked(move |_| {
            if let Some(pid) = *mm.selected.borrow() {
                // SIGTERM (a polite request); the kernel only allows it for the user's own processes
                let _ = Command::new("kill").arg("-TERM").arg(pid.to_string()).status();
            }
        });
        bar.append(&end);
        procs.append(&bar);
        stack.add_titled(&procs, Some("procs"), "Processes");

        let root = gtk::Box::new(gtk::Orientation::Vertical, px(8));
        root.set_margin_top(px(10));
        root.append(&switcher);
        stack.set_vexpand(true);
        root.append(&stack);

        m.tick();
        let mm = m.clone();
        let src = glib::timeout_add_local(Duration::from_secs(2), move || {
            mm.tick();
            glib::ControlFlow::Continue
        });
        let src = RefCell::new(Some(src));
        win.connect_close_request(move |_| {
            if let Some(s) = src.borrow_mut().take() {
                s.remove();
            }
            glib::Propagation::Proceed
        });
        root.upcast()
    })
}
