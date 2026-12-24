//! Who goes next (spec docs/specs/fair-queue.md). Pure: time comes in as seconds, users as opaque numbers.

use std::collections::HashMap;

pub type Id = u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Interactive,
    Background,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// A request for another model that waited this long stops new admissions for the loaded one.
    pub max_wait_s: f64,
    /// Most slots one user holds while another user waits for the same model.
    pub user_cap: u32,
    /// Slots of a model background work never takes (only for models with more slots than this).
    pub background_reserve: u32,
    /// Rough cost of a model switch, only for the wait estimate.
    pub switch_s: f64,
    /// Answer time assumed until a model has finished requests.
    pub default_answer_s: f64,
}

impl Default for Config {
    fn default() -> Self {
        Config { max_wait_s: 300.0, user_cap: 2, background_reserve: 1, switch_s: 20.0, default_answer_s: 30.0 }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Counts {
    pub running: u32,
    pub waiting: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Mine {
    /// 1 = next; 0 = nothing waiting.
    pub position: u32,
    pub running: u32,
    pub wait_s: u64,
}

#[derive(Clone, Debug)]
struct Req {
    id: Id,
    model: String,
    user: u64,
    class: Class,
    since: f64,
}

#[derive(Clone)]
pub struct Sched {
    cfg: Config,
    slots: HashMap<String, u32>,
    current: Option<String>,
    waiting: Vec<Req>,
    running: Vec<Req>,
    served: HashMap<u64, u64>,
    tick: u64,
    next_id: Id,
    answer_s: HashMap<String, f64>,
}

const LEARN: f64 = 0.3;

impl Sched {
    pub fn new(cfg: Config, slots: HashMap<String, u32>, current: Option<String>) -> Self {
        Sched { cfg, slots, current, waiting: vec![], running: vec![], served: HashMap::new(), tick: 0, next_id: 1, answer_s: HashMap::new() }
    }

    pub fn enqueue(&mut self, model: &str, user: u64, class: Class, now: f64) -> Id {
        let id = self.next_id;
        self.next_id += 1;
        self.waiting.push(Req { id, model: model.to_string(), user, class, since: now });
        id
    }

    pub fn cancel(&mut self, id: Id) {
        self.waiting.retain(|r| r.id != id);
    }

    pub fn finish(&mut self, id: Id, now: f64) {
        let Some(i) = self.running.iter().position(|r| r.id == id) else { return };
        let r = self.running.remove(i);
        let took = (now - r.since).max(0.0);
        let avg = self.answer_s.entry(r.model).or_insert(self.cfg.default_answer_s);
        *avg += LEARN * (took - *avg);
    }

    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    pub fn counts(&self) -> Counts {
        Counts { running: self.running.len() as u32, waiting: self.waiting.len() as u32 }
    }

    /// Does anybody but this user wait or run?
    pub fn others(&self, user: u64) -> bool {
        self.waiting.iter().chain(&self.running).any(|r| r.user != user)
    }

    fn slots_of(&self, model: &str) -> u32 {
        self.slots.get(model).copied().unwrap_or(1).max(1)
    }

    /// Background requests count only while no interactive request waits.
    fn eligible(&self) -> Vec<&Req> {
        let chats = self.waiting.iter().any(|r| r.class == Class::Interactive);
        self.waiting.iter().filter(|r| !chats || r.class == Class::Interactive).collect()
    }

    /// The model to serve now, and in forced mode the age limit for its requests (older than the oldest other model's).
    fn target(&self, now: f64) -> Option<(String, Option<f64>)> {
        let el = self.eligible();
        let oldest = el.iter().min_by(|a, b| a.since.total_cmp(&b.since).then(a.id.cmp(&b.id)))?;
        if let Some(cur) = &self.current {
            let others = el.iter().filter(|r| &r.model != cur);
            let oldest_other = others.clone().map(|r| r.since).min_by(f64::total_cmp);
            let forced = others.clone().any(|r| now - r.since >= self.cfg.max_wait_s);
            if forced {
                return Some((oldest.model.clone(), oldest_other));
            }
            if el.iter().any(|r| &r.model == cur) {
                return Some((cur.clone(), None));
            }
        }
        Some((oldest.model.clone(), None))
    }

    pub fn admit(&mut self, now: f64) -> Vec<Id> {
        let mut out = vec![];
        while let Some((model, cutoff)) = self.target(now) {
            if self.current.as_deref() != Some(model.as_str()) {
                if !self.running.is_empty() {
                    break;
                }
                self.current = Some(model.clone());
            }
            let slots = self.slots_of(&model);
            if self.running.len() as u32 >= slots {
                break;
            }
            let Some(id) = self.pick(&model, slots, cutoff) else { break };
            let i = self.waiting.iter().position(|r| r.id == id).expect("picked from waiting");
            let mut r = self.waiting.remove(i);
            self.tick += 1;
            self.served.insert(r.user, self.tick);
            r.since = now;
            self.running.push(r);
            out.push(id);
        }
        out
    }

    fn pick(&self, model: &str, slots: u32, cutoff: Option<f64>) -> Option<Id> {
        let bg_running = self.running.iter().filter(|r| r.class == Class::Background).count() as u32;
        let bg_limit = if slots > self.cfg.background_reserve { slots - self.cfg.background_reserve } else { slots };
        let cands: Vec<&Req> = self
            .eligible()
            .into_iter()
            .filter(|r| r.model == model)
            .filter(|r| cutoff.is_none_or(|c| r.since <= c))
            .filter(|r| r.class == Class::Interactive || bg_running < bg_limit)
            .collect();
        let held = |u: u64| self.running.iter().filter(|r| r.user == u).count() as u32;
        cands
            .iter()
            .filter(|r| held(r.user) < self.cfg.user_cap || cands.iter().all(|o| o.user == r.user))
            .min_by(|a, b| {
                let (sa, sb) = (self.served.get(&a.user).copied().unwrap_or(0), self.served.get(&b.user).copied().unwrap_or(0));
                sa.cmp(&sb).then(a.since.total_cmp(&b.since)).then(a.id.cmp(&b.id))
            })
            .map(|r| r.id)
    }

    fn answer_of(&self, model: &str) -> f64 {
        self.answer_s.get(model).copied().unwrap_or(self.cfg.default_answer_s)
    }

    /// The viewer's place and rough wait: the rules above run forward on a copy, answers ending after the model's average time.
    pub fn mine(&self, user: u64, now: f64) -> Mine {
        let running = self.running.iter().filter(|r| r.user == user).count() as u32;
        if !self.waiting.iter().any(|r| r.user == user) {
            return Mine { position: 0, running, wait_s: 0 };
        }
        let mut sim = self.clone();
        let mut t = now;
        let mut ahead = 0;
        // planned end of every running answer; at least a second away so the clock always moves
        let mut ends: Vec<(Id, f64)> = sim.running.iter().map(|r| (r.id, (r.since + sim.answer_of(&r.model)).max(now + 1.0))).collect();
        for _ in 0..10_000 {
            let before = sim.current.clone();
            let admitted = sim.admit(t);
            let start = if sim.current != before && !admitted.is_empty() { t + sim.cfg.switch_s } else { t };
            for id in admitted {
                let r = sim.running.iter().find(|r| r.id == id).expect("admitted runs");
                if r.user == user {
                    return Mine { position: ahead + 1, running, wait_s: (start - now).max(0.0).round() as u64 };
                }
                ahead += 1;
                ends.push((id, start + sim.answer_of(&r.model)));
            }
            let Some(i) = (0..ends.len()).min_by(|&a, &b| ends[a].1.total_cmp(&ends[b].1)) else { break };
            let (id, end) = ends.remove(i);
            t = t.max(end);
            sim.finish(id, t);
        }
        Mine { position: ahead + 1, running, wait_s: (t - now).max(0.0).round() as u64 }
    }
}
